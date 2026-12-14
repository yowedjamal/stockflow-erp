use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use best_domain::{AuditAction, Module, Permission};
use serde::Deserialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::audit;
use crate::auth::{self, ApiError, AuthUser};
use crate::state::AppState;

#[derive(FromRow, serde::Serialize)]
pub struct UserRow {
    id: String,
    login: String,
    display_name: String,
    role_id: String,
    role_name: Option<String>,
    is_supervisor: i64,
    is_active: i64,
}

pub async fn list(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<UserRow>>, ApiError> {
    auth.require(Module::Admin, Permission::Read)?;
    let rows = sqlx::query_as::<_, UserRow>(
        "SELECT u.id, u.login, u.display_name, u.role_id, r.name AS role_name,
                u.is_supervisor, u.is_active
         FROM users u LEFT JOIN roles r ON r.id = u.role_id ORDER BY u.login",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}

#[derive(FromRow, serde::Serialize)]
pub struct RoleRow {
    id: String,
    name: String,
    description: String,
    users: i64,
}

/// Roles — the client needs them to populate the role picker when creating
/// or editing a user.
pub async fn list_roles(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<RoleRow>>, ApiError> {
    auth.require(Module::Admin, Permission::Read)?;
    let rows = sqlx::query_as::<_, RoleRow>(
        "SELECT r.id, r.name, r.description,
                (SELECT COUNT(*) FROM users u WHERE u.role_id = r.id) AS users
         FROM roles r ORDER BY r.name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
pub struct UserUpdate {
    display_name: String,
    role_id: String, // TEXT ids — "role-supervisor" as well as uuids
    is_active: bool,
}

/// Edit a user — name, role and active flag (the legacy app had separate
/// windows for each).
pub async fn update(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
    Json(input): Json<UserUpdate>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Admin, Permission::Update)?;
    if id == auth.user.id && !input.is_active {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "you cannot deactivate your own account",
        ));
    }
    let n = sqlx::query("UPDATE users SET display_name=?1, role_id=?2, is_active=?3 WHERE id=?4")
        .bind(&input.display_name)
        .bind(input.role_id.to_string())
        .bind(input.is_active as i64)
        .bind(id.to_string())
        .execute(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
        .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "user not found"));
    }
    if !input.is_active {
        let _ = sqlx::query("DELETE FROM sessions WHERE user_id = ?1")
            .bind(id.to_string())
            .execute(&state.pool)
            .await;
    }
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Update,
        "user",
        Some(id),
        serde_json::json!({"display_name": input.display_name}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct ResetPasswordInput {
    password: String,
}

/// Admin-driven password reset — invalidates the user's open sessions.
pub async fn reset_password(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
    Json(input): Json<ResetPasswordInput>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Admin, Permission::Update)?;
    if input.password.len() < 8 {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "password must be ≥ 8 chars",
        ));
    }
    let n = sqlx::query("UPDATE users SET password_hash=?1 WHERE id=?2")
        .bind(auth::hash_password(&input.password))
        .bind(id.to_string())
        .execute(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
        .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "user not found"));
    }
    if id != auth.user.id {
        let _ = sqlx::query("DELETE FROM sessions WHERE user_id = ?1")
            .bind(id.to_string())
            .execute(&state.pool)
            .await;
    }
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Update,
        "user",
        Some(id),
        serde_json::json!({"changed": "password"}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct UserInput {
    login: String,
    display_name: String,
    password: String,
    role_id: String, // TEXT ids — "role-supervisor" as well as uuids
}

/// Create a user — replaces the legacy UTILISATEUR table where the password
/// column had unverifiable hashing. Here: argon2id, always.
pub async fn create(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<UserInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Admin, Permission::Create)?;
    if input.password.len() < 8 {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "password must be ≥ 8 chars",
        ));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, login, display_name, password_hash, role_id)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )
    .bind(id.to_string())
    .bind(&input.login)
    .bind(&input.display_name)
    .bind(auth::hash_password(&input.password))
    .bind(input.role_id.to_string())
    .execute(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::CONFLICT, "login already exists"))?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "user",
        Some(id),
        serde_json::json!({"login": input.login}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": id})))
}

#[derive(Deserialize)]
pub struct RoleInput {
    name: String,
    description: Option<String>,
}

/// Create a custom role — starts with no grants, edited on the roles screen.
pub async fn create_role(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<RoleInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Admin, Permission::Create)?;
    let id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO roles (id, name, description) VALUES (?1, ?2, ?3)")
        .bind(&id)
        .bind(input.name.trim())
        .bind(input.description.as_deref().unwrap_or(""))
        .execute(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::CONFLICT, "role already exists"))?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "role",
        Uuid::parse_str(&id).ok(),
        serde_json::json!({"role_id": id, "name": input.name}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": id})))
}

/// Delete a role — refused while users still carry it.
pub async fn delete_role(
    auth: AuthUser,
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Admin, Permission::Delete)?;
    let users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role_id = ?1")
        .bind(&id)
        .fetch_one(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    if users > 0 {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "des utilisateurs ont encore ce rôle",
        ));
    }
    sqlx::query("DELETE FROM role_grants WHERE role_id = ?1")
        .bind(&id)
        .execute(&state.pool)
        .await
        .ok();
    let n = sqlx::query("DELETE FROM roles WHERE id = ?1")
        .bind(&id)
        .execute(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
        .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "rôle introuvable"));
    }
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Delete,
        "role",
        Uuid::parse_str(&id).ok(),
        serde_json::json!({"role_id": id}),
    )
    .await;
    Ok(Json(serde_json::json!({"ok": true})))
}

#[derive(serde::Serialize)]
pub struct GrantRow {
    module: String,
    permissions: Vec<String>,
}

/// Grants of one role — the checkbox matrix on the roles screen.
pub async fn role_grants(
    auth: AuthUser,
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<GrantRow>>, ApiError> {
    auth.require(Module::Admin, Permission::Read)?;
    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT module, permissions FROM role_grants WHERE role_id = ?1 ORDER BY module",
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    let grants = rows
        .into_iter()
        .map(|(module, perms)| GrantRow {
            module,
            permissions: serde_json::from_str(&perms).unwrap_or_default(),
        })
        .collect();
    Ok(Json(grants))
}

#[derive(Deserialize)]
pub struct GrantInput {
    module: String,
    permissions: Vec<String>,
}

fn valid_module(name: &str) -> bool {
    serde_json::from_str::<Module>(&format!("\"{name}\"")).is_ok()
}

fn valid_permission(name: &str) -> bool {
    serde_json::from_str::<Permission>(&format!("\"{name}\"")).is_ok()
}

/// Replace a role's whole grant matrix — one row per granted module.
pub async fn put_role_grants(
    auth: AuthUser,
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(grants): Json<Vec<GrantInput>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Admin, Permission::Admin)?;
    let role_exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roles WHERE id = ?1")
        .bind(&id)
        .fetch_one(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    if role_exists == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "rôle introuvable"));
    }
    for g in &grants {
        if !valid_module(&g.module) || g.permissions.iter().any(|p| !valid_permission(p)) {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "module ou permission invalide",
            ));
        }
    }
    let mut tx = state
        .pool
        .begin()
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    sqlx::query("DELETE FROM role_grants WHERE role_id = ?1")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    for g in grants {
        sqlx::query("INSERT INTO role_grants (role_id, module, permissions) VALUES (?1, ?2, ?3)")
            .bind(&id)
            .bind(&g.module)
            .bind(serde_json::to_string(&g.permissions).unwrap_or_default())
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    }
    tx.commit()
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Update,
        "role",
        Uuid::parse_str(&id).ok(),
        serde_json::json!({"role_id": id, "grants": true}),
    )
    .await;
    Ok(Json(serde_json::json!({"ok": true})))
}
