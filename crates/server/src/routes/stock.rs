use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use best_domain::{AuditAction, Module, Permission};
use rust_decimal::Decimal;
use serde::Deserialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::audit;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

#[derive(FromRow, serde::Serialize)]
pub struct LevelRow {
    product_id: String,
    reference: Option<String>,
    name: Option<String>,
    physical: String,
    reserved: String,
    available: String,
}

pub async fn levels(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<LevelRow>>, ApiError> {
    auth.require(Module::Stock, Permission::Read)?;
    let rows = sqlx::query_as::<_, LevelRow>(
        "SELECT l.product_id, p.reference, p.name,
                CAST(l.physical AS TEXT) AS physical,
                CAST(l.reserved AS TEXT) AS reserved,
                CAST(l.physical - l.reserved AS TEXT) AS available
         FROM stock_levels l LEFT JOIN products p ON p.id = l.product_id
         ORDER BY p.name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}

#[derive(FromRow, serde::Serialize)]
pub struct MovementRow {
    id: String,
    product_id: String,
    kind: String,
    quantity: String,
    document_type: Option<String>,
    document_id: Option<String>,
    at: String,
}

pub async fn movements(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<MovementRow>>, ApiError> {
    auth.require(Module::Stock, Permission::Read)?;
    let rows = sqlx::query_as::<_, MovementRow>(
        "SELECT id, product_id, kind, CAST(quantity AS TEXT) AS quantity,
                document_type, document_id, at
         FROM stock_movements ORDER BY at DESC LIMIT 500",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
pub struct MovementInput {
    product_id: Uuid,
    kind: String,              // receipt | issue | adjustment | return | transfer
    quantity: Decimal,         // signed
    reason_id: Option<String>, // issue_reasons use text ids
}

/// Manual stock movement — one ledger write + one balance update, atomic.
/// Replaces the legacy ENTRE/SORTIE/MOUVEMENT/MvtStock/Journalstock fan-out.
pub async fn post_movement(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<MovementInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Stock, Permission::Create)?;
    match input.kind.as_str() {
        "receipt" | "issue" | "adjustment" | "return" | "transfer" => {}
        _ => return Err(ApiError(StatusCode::BAD_REQUEST, "unknown movement kind")),
    }
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let id = Uuid::new_v4();
    let mut tx = state.pool.begin().await.map_err(|_| bad())?;
    sqlx::query(
        "INSERT INTO stock_movements (id, product_id, kind, quantity, reason_id, recorded_by)
         VALUES (?1,?2,?3,?4,?5,?6)",
    )
    .bind(id.to_string())
    .bind(input.product_id.to_string())
    .bind(&input.kind)
    .bind(input.quantity.to_string())
    .bind(input.reason_id.map(|r| r.to_string()))
    .bind(auth.user.id.to_string())
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;
    sqlx::query(
        "INSERT INTO stock_levels (product_id, physical) VALUES (?1, ?2)
         ON CONFLICT (product_id) DO UPDATE SET physical = physical + ?2",
    )
    .bind(input.product_id.to_string())
    .bind(input.quantity.to_string())
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;
    tx.commit().await.map_err(|_| bad())?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "stock_movement",
        Some(id),
        serde_json::json!({"kind": input.kind, "qty": input.quantity.to_string()}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": id})))
}
