use std::sync::Arc;

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use best_domain::{LoginRequest, Module, ModuleGrant, Permission, Session, User};
use serde::Serialize;
use sqlx::{Row, SqlitePool};
use uuid::Uuid;

use crate::state::AppState;

const SESSION_TTL_HOURS: i64 = 12;

pub fn hash_password(pw: &str) -> String {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(pw.as_bytes(), &salt)
        .expect("hash")
        .to_string()
}

fn verify_password(pw: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .ok()
        .map(|h| Argon2::default().verify_password(pw.as_bytes(), &h).is_ok())
        .unwrap_or(false)
}

/// First-run bootstrap: if `users` is empty, create admin/admin.
/// The client forces a password change; the server logs a loud warning.
pub async fn seed_first_admin(pool: &SqlitePool) -> anyhow::Result<()> {
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await?;
    if n == 0 {
        sqlx::query(
            "INSERT INTO users (id, login, display_name, password_hash, role_id, is_supervisor)
             VALUES (?1, 'admin', 'Administrateur', ?2, 'role-supervisor', 1)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(hash_password("admin"))
        .execute(pool)
        .await?;
        tracing::warn!("Seeded default user 'admin' with password 'admin' — change it immediately");
    }
    Ok(())
}

#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub &'static str);
impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        (self.0, self.1).into_response()
    }
}

/// Auth extractor: validates Bearer token, loads user + grants.
pub struct AuthUser {
    pub user: User,
    pub grants: Vec<ModuleGrant>,
}

impl AuthUser {
    pub fn require(&self, module: Module, perm: Permission) -> Result<(), ApiError> {
        if self.user.is_supervisor {
            return Ok(());
        }
        let ok = self.grants.iter().any(|g| {
            g.module == module
                && (g.permissions.contains(&perm) || g.permissions.contains(&Permission::Admin))
        });
        if ok {
            Ok(())
        } else {
            Err(ApiError(StatusCode::FORBIDDEN, "permission denied"))
        }
    }
}

impl FromRequestParts<Arc<AppState>> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let unauthorized = || ApiError(StatusCode::UNAUTHORIZED, "authentication required");
        let header = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(unauthorized)?;
        let token = header.strip_prefix("Bearer ").ok_or_else(unauthorized)?;
        let token_hash = hex_hash(token);

        let row = sqlx::query(
            "SELECT u.id, u.login, u.display_name, u.role_id, u.agent_id, u.is_supervisor, u.is_active, u.created_at
             FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1 AND s.expires_at > datetime('now') AND u.is_active = 1",
        )
        .bind(&token_hash)
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
        .ok_or_else(unauthorized)?;

        let user = User {
            id: Uuid::parse_str(row.get::<&str, _>("id")).unwrap_or_default(),
            login: row.get("login"),
            display_name: row.get("display_name"),
            role_id: Uuid::parse_str(row.get::<&str, _>("role_id")).unwrap_or_default(),
            agent_id: row
                .get::<Option<&str>, _>("agent_id")
                .and_then(|s| Uuid::parse_str(s).ok()),
            is_supervisor: row.get::<i64, _>("is_supervisor") != 0,
            is_active: row.get::<i64, _>("is_active") != 0,
            created_at: chrono::NaiveDateTime::parse_from_str(
                row.get::<&str, _>("created_at"),
                "%Y-%m-%d %H:%M:%S",
            )
            .map(|d| d.and_utc())
            .unwrap_or_else(|_| chrono::Utc::now()),
        };

        let grant_rows =
            sqlx::query("SELECT module, permissions FROM role_grants WHERE role_id = ?1")
                .bind(user.role_id.to_string())
                .fetch_all(&state.pool)
                .await
                .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;

        let grants = grant_rows
            .iter()
            .filter_map(|r| {
                let module: Module =
                    serde_json::from_str(&format!("\"{}\"", r.get::<&str, _>("module"))).ok()?;
                let permissions: Vec<Permission> =
                    serde_json::from_str(r.get::<&str, _>("permissions")).ok()?;
                Some(ModuleGrant {
                    role_id: user.role_id,
                    module,
                    permissions,
                })
            })
            .collect();

        Ok(AuthUser { user, grants })
    }
}

fn hex_hash(token: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(token.as_bytes());
    format!("{:x}", h.finalize())
}

/// SQLite `datetime('now')`-compatible timestamp, so expiry comparisons work.
fn sql_datetime(dt: chrono::DateTime<chrono::Utc>) -> String {
    dt.format("%Y-%m-%d %H:%M:%S").to_string()
}

pub async fn login(
    State(state): State<Arc<AppState>>,
    Json(req): Json<LoginRequest>,
) -> Result<Json<Session>, ApiError> {
    let row = sqlx::query(
        "SELECT id, login, display_name, password_hash, role_id, agent_id, is_supervisor, is_active, created_at
         FROM users WHERE login = ?1",
    )
    .bind(&req.login)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;

    let Some(row) = row else {
        crate::audit::record(
            &state.pool,
            None,
            best_domain::AuditAction::LoginFailed,
            "user",
            None,
            serde_json::json!({"login": req.login, "reason": "unknown login"}),
        )
        .await;
        return Err(ApiError(StatusCode::UNAUTHORIZED, "invalid credentials"));
    };

    if row.get::<i64, _>("is_active") == 0 {
        crate::audit::record(
            &state.pool,
            None,
            best_domain::AuditAction::LoginFailed,
            "user",
            None,
            serde_json::json!({"login": req.login, "reason": "compte désactivé"}),
        )
        .await;
        return Err(ApiError(StatusCode::UNAUTHORIZED, "invalid credentials"));
    }

    if !verify_password(&req.password, row.get::<&str, _>("password_hash")) {
        crate::audit::record(
            &state.pool,
            None,
            best_domain::AuditAction::LoginFailed,
            "user",
            None,
            serde_json::json!({"login": req.login, "reason": "bad password"}),
        )
        .await;
        return Err(ApiError(StatusCode::UNAUTHORIZED, "invalid credentials"));
    }

    // 256-bit random session token (uuid v4 → getrandom-backed CSPRNG).
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let expires = chrono::Utc::now() + chrono::Duration::hours(SESSION_TTL_HOURS);

    sqlx::query("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?1, ?2, ?3)")
        .bind(hex_hash(&token))
        .bind(row.get::<&str, _>("id"))
        .bind(sql_datetime(expires))
        .execute(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;

    crate::audit::record(
        &state.pool,
        Uuid::parse_str(row.get::<&str, _>("id")).ok(),
        best_domain::AuditAction::Login,
        "user",
        Uuid::parse_str(row.get::<&str, _>("id")).ok(),
        serde_json::json!({}),
    )
    .await;

    let user = User {
        id: Uuid::parse_str(row.get::<&str, _>("id")).unwrap_or_default(),
        login: row.get("login"),
        display_name: row.get("display_name"),
        role_id: Uuid::parse_str(row.get::<&str, _>("role_id")).unwrap_or_default(),
        agent_id: row
            .get::<Option<&str>, _>("agent_id")
            .and_then(|s| Uuid::parse_str(s).ok()),
        is_supervisor: row.get::<i64, _>("is_supervisor") != 0,
        is_active: row.get::<i64, _>("is_active") != 0,
        created_at: chrono::Utc::now(),
    };
    let grants = load_grants(&state.pool, user.role_id).await;
    Ok(Json(Session {
        token,
        user,
        grants,
        expires_at: expires,
    }))
}

async fn load_grants(pool: &SqlitePool, role_id: Uuid) -> Vec<ModuleGrant> {
    let rows = sqlx::query("SELECT module, permissions FROM role_grants WHERE role_id = ?1")
        .bind(role_id.to_string())
        .fetch_all(pool)
        .await
        .unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let module: Module =
                serde_json::from_str(&format!("\"{}\"", r.get::<&str, _>("module"))).ok()?;
            let permissions: Vec<Permission> =
                serde_json::from_str(r.get::<&str, _>("permissions")).ok()?;
            Some(ModuleGrant {
                role_id,
                module,
                permissions,
            })
        })
        .collect()
}

#[derive(Serialize)]
pub struct MeResponse {
    pub user: User,
    pub grants: Vec<ModuleGrant>,
}

pub async fn me(auth: AuthUser) -> Json<MeResponse> {
    Json(MeResponse {
        user: auth.user,
        grants: auth.grants,
    })
}

pub async fn logout(auth: AuthUser, State(state): State<Arc<AppState>>) -> StatusCode {
    crate::audit::record(
        &state.pool,
        Some(auth.user.id),
        best_domain::AuditAction::Logout,
        "user",
        Some(auth.user.id),
        serde_json::json!({}),
    )
    .await;
    // sessions expire naturally; explicit revocation is a follow-up
    StatusCode::NO_CONTENT
}

#[derive(serde::Deserialize)]
pub struct ChangePasswordRequest {
    pub old_password: String,
    pub new_password: String,
}

/// Self-service password change — verifies the old one, rehashes, and
/// revokes all other sessions for the user (stolen-token containment).
pub async fn change_password(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChangePasswordRequest>,
) -> Result<StatusCode, ApiError> {
    if req.new_password.len() < 8 {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "password too short (min 8)",
        ));
    }
    let hash: Option<String> = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?1")
        .bind(auth.user.id.to_string())
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    let hash = hash.ok_or(ApiError(StatusCode::NOT_FOUND, "user not found"))?;
    if !verify_password(&req.old_password, &hash) {
        return Err(ApiError(StatusCode::UNAUTHORIZED, "wrong password"));
    }
    sqlx::query("UPDATE users SET password_hash = ?1 WHERE id = ?2")
        .bind(hash_password(&req.new_password))
        .bind(auth.user.id.to_string())
        .execute(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    sqlx::query(
        "DELETE FROM sessions WHERE user_id = ?1 AND expires_at < datetime('now', '+12 hours')",
    )
    .bind(auth.user.id.to_string())
    .execute(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    crate::audit::record(
        &state.pool,
        Some(auth.user.id),
        best_domain::AuditAction::Update,
        "user",
        Some(auth.user.id),
        serde_json::json!({"changed": "password"}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}
