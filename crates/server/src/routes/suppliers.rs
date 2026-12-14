use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use best_domain::{AuditAction, Module, Permission};
use serde::Deserialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::audit;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

#[derive(FromRow, serde::Serialize)]
pub struct SupplierRow {
    id: String,
    number: String,
    name: String,
    phone: Option<String>,
    email: Option<String>,
    address: Option<String>,
}

pub async fn list(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<SupplierRow>>, ApiError> {
    auth.require(Module::Tiers, Permission::Read)?;
    let rows = sqlx::query_as::<_, SupplierRow>(
        "SELECT id, number, name, phone, email, address FROM suppliers
         WHERE is_active = 1 ORDER BY name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
pub struct SupplierInput {
    name: String,
    phone: Option<String>,
    email: Option<String>,
    address: Option<String>,
}

pub async fn create(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<SupplierInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Tiers, Permission::Create)?;
    if input.name.trim().is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, "supplier name required"));
    }
    let id = Uuid::new_v4();
    let number = format!("FR-{}", &Uuid::new_v4().to_string()[..8]);
    sqlx::query(
        "INSERT INTO suppliers (id, number, name, phone, email, address)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )
    .bind(id.to_string())
    .bind(&number)
    .bind(&input.name)
    .bind(&input.phone)
    .bind(&input.email)
    .bind(&input.address)
    .execute(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "supplier",
        Some(id),
        serde_json::json!({"number": number}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": id, "number": number})))
}

pub async fn update(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(input): Json<SupplierInput>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Tiers, Permission::Update)?;
    if input.name.trim().is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, "supplier name required"));
    }
    let n = sqlx::query("UPDATE suppliers SET name=?1, phone=?2, email=?3, address=?4 WHERE id=?5")
        .bind(&input.name)
        .bind(&input.phone)
        .bind(&input.email)
        .bind(&input.address)
        .bind(id.to_string())
        .execute(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
        .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "supplier not found"));
    }
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Update,
        "supplier",
        Some(id),
        serde_json::json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Soft delete — `is_active = 0`, keeps history.
pub async fn delete(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Tiers, Permission::Delete)?;
    let n = sqlx::query("UPDATE suppliers SET is_active = 0 WHERE id = ?1")
        .bind(id.to_string())
        .execute(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
        .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "supplier not found"));
    }
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Delete,
        "supplier",
        Some(id),
        serde_json::json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}
