use std::sync::Arc;

use axum::extract::State;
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
}

/// Roles — the client needs them to populate the role picker when creating
/// or editing a user.
pub async fn list_roles(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<RoleRow>>, ApiError> {
    auth.require(Module::Admin, Permission::Read)?;
    let rows =
        sqlx::query_as::<_, RoleRow>("SELECT id, name, description FROM roles ORDER BY name")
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
