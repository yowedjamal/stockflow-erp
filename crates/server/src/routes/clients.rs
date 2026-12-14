use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use best_domain::{AuditAction, ClientKind, Module, Permission};
use serde::Deserialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::audit;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

#[derive(FromRow, serde::Serialize)]
pub struct ClientRow {
    id: String,
    number: String,
    kind: String,
    name: String,
    ifu: Option<String>,
    phone: Option<String>,
    email: Option<String>,
    is_active: i64,
}

const COLS: &str = "id, number, kind, name, ifu, phone, email, is_active";

pub async fn list(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<ClientRow>>, ApiError> {
    auth.require(Module::Tiers, Permission::Read)?;
    let rows = sqlx::query_as::<_, ClientRow>(&format!(
        "SELECT {COLS} FROM clients WHERE is_active = 1 ORDER BY name"
    ))
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}

pub async fn get(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<ClientRow>, ApiError> {
    auth.require(Module::Tiers, Permission::Read)?;
    let row = sqlx::query_as::<_, ClientRow>(&format!("SELECT {COLS} FROM clients WHERE id = ?1"))
        .bind(id.to_string())
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "client not found"))?;
    Ok(Json(row))
}

#[derive(Deserialize)]
pub struct ClientInput {
    number: String,
    kind: ClientKind,
    name: String,
    ifu: Option<String>,
    phone: Option<String>,
    email: Option<String>,
}

pub async fn create(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<ClientInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Tiers, Permission::Create)?;
    let id = Uuid::new_v4();
    let kind = serde_json::to_value(input.kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "private".into());
    sqlx::query(
        "INSERT INTO clients (id, number, kind, name, ifu, phone, email)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )
    .bind(id.to_string())
    .bind(&input.number)
    .bind(&kind)
    .bind(&input.name)
    .bind(&input.ifu)
    .bind(&input.phone)
    .bind(&input.email)
    .execute(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::CONFLICT, "client number already exists"))?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "client",
        Some(id),
        serde_json::json!({"number": input.number}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": id})))
}

pub async fn update(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(input): Json<ClientInput>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Tiers, Permission::Update)?;
    let kind = serde_json::to_value(input.kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "private".into());
    let n = sqlx::query(
        "UPDATE clients SET number=?1, kind=?2, name=?3, ifu=?4, phone=?5, email=?6 WHERE id=?7",
    )
    .bind(&input.number)
    .bind(&kind)
    .bind(&input.name)
    .bind(&input.ifu)
    .bind(&input.phone)
    .bind(&input.email)
    .bind(id.to_string())
    .execute(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
    .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "client not found"));
    }
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Update,
        "client",
        Some(id),
        serde_json::json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Soft delete — `is_active = 0`, keeps history (was WinDev's hard delete).
pub async fn delete(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Tiers, Permission::Delete)?;
    let n = sqlx::query("UPDATE clients SET is_active = 0 WHERE id = ?1")
        .bind(id.to_string())
        .execute(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
        .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "client not found"));
    }
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Delete,
        "client",
        Some(id),
        serde_json::json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}
