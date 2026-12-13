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
    is_supervisor: i64,
    is_active: i64,
}

pub async fn list(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<UserRow>>, ApiError> {
    auth.require(Module::Admin, Permission::Read)?;
    let rows = sqlx::query_as::<_, UserRow>(
        "SELECT id, login, display_name, role_id, is_supervisor, is_active FROM users ORDER BY login",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
pub struct UserInput {
    login: String,
    display_name: String,
    password: String,
    role_id: Uuid,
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
