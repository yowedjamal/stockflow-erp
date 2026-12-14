use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use best_domain::{AuditAction, Module, Permission};
use serde::Deserialize;
use sqlx::FromRow;
use uuid::Uuid;

use super::shared::to_json;
use crate::audit;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

#[derive(FromRow, serde::Serialize)]
pub struct DeliveryRow {
    id: String,
    number: String,
    client_id: String,
    date: String,
    status: String,
}

pub async fn list(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<DeliveryRow>>, ApiError> {
    auth.require(Module::Sales, Permission::Read)?;
    let rows = sqlx::query_as::<_, DeliveryRow>(
        "SELECT id, number, client_id, date, status FROM delivery_notes ORDER BY date DESC LIMIT 500",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}

pub async fn get(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Sales, Permission::Read)?;
    let d = sqlx::query(
        "SELECT d.*, c.name AS client_name FROM delivery_notes d
         LEFT JOIN clients c ON c.id = d.client_id WHERE d.id = ?1",
    )
    .bind(id.to_string())
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
    .ok_or(ApiError(StatusCode::NOT_FOUND, "delivery note not found"))?;
    let lines = sqlx::query(
        "SELECT id, product_id, label, CAST(quantity AS TEXT) AS quantity, sort
         FROM delivery_note_lines WHERE note_id = ?1 ORDER BY sort",
    )
    .bind(id.to_string())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(serde_json::json!({
        "note": to_json(&d),
        "lines": lines.iter().map(to_json).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize)]
pub struct VoidInput {
    reason: String,
}

/// Void a delivery note — replaces the BLSUPPR tombstone table.
pub async fn void_note(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(input): Json<VoidInput>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Sales, Permission::Delete)?;
    let n = sqlx::query(
        "UPDATE delivery_notes SET status='voided', voided_at=datetime('now'), void_reason=?1
         WHERE id=?2 AND status != 'voided'",
    )
    .bind(&input.reason)
    .bind(id.to_string())
    .execute(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
    .rows_affected();
    if n == 0 {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "delivery note not found or already voided",
        ));
    }
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Void,
        "delivery_note",
        Some(id),
        serde_json::json!({"reason": input.reason}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Mark delivered — the physical handover step.
pub async fn mark_delivered(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Sales, Permission::Update)?;
    let n =
        sqlx::query("UPDATE delivery_notes SET status='delivered' WHERE id=?1 AND status='draft'")
            .bind(id.to_string())
            .execute(&state.pool)
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
            .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::CONFLICT, "not a draft delivery note"));
    }
    Ok(StatusCode::NO_CONTENT)
}
