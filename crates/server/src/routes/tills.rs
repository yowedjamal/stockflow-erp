use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use best_domain::{AuditAction, Module, Permission};
use rust_decimal::Decimal;
use serde::Deserialize;
use sqlx::{FromRow, Row};
use uuid::Uuid;

use super::shared::to_json;
use crate::audit;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

#[derive(FromRow, serde::Serialize)]
pub struct TillRow {
    id: String,
    code: String,
    name: String,
}

pub async fn list(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<TillRow>>, ApiError> {
    auth.require(Module::Pos, Permission::Read)?;
    let rows = sqlx::query_as::<_, TillRow>("SELECT id, code, name FROM tills ORDER BY code")
        .fetch_all(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}

/// Currently open session for a till (or this user's latest open session).
pub async fn current(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Pos, Permission::Read)?;
    let row = sqlx::query(
        "SELECT * FROM till_sessions WHERE closed_at IS NULL ORDER BY opened_at DESC LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(
        row.as_ref().map(to_json).unwrap_or(serde_json::Value::Null),
    ))
}

#[derive(Deserialize)]
pub struct OpenInput {
    till_id: String,        // tills use text ids ("till-1"), not UUIDs
    opening_float: Decimal, // fond de caisse — REQ_FondCaisse
}

/// Open a till session — was OP_CAISSE.DateHeureOuverture.
pub async fn open(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<OpenInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Pos, Permission::Validate)?;
    let existing: Option<String> =
        sqlx::query_scalar("SELECT id FROM till_sessions WHERE till_id = ?1 AND closed_at IS NULL")
            .bind(input.till_id.to_string())
            .fetch_optional(&state.pool)
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    if existing.is_some() {
        return Err(ApiError(StatusCode::CONFLICT, "till already open"));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO till_sessions (id, till_id, opened_at, opening_float, opened_by)
         VALUES (?1, ?2, datetime('now'), ?3, ?4)",
    )
    .bind(id.to_string())
    .bind(input.till_id.to_string())
    .bind(input.opening_float.to_string())
    .bind(auth.user.id.to_string())
    .execute(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "till_session",
        Some(id),
        serde_json::json!({"float": input.opening_float.to_string()}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": id})))
}

#[derive(Deserialize)]
pub struct CloseInput {
    counted: Decimal, // physical count — used for the clôture gap report (ETAT_ClotCA)
}

/// Close a till session — computes expected cash = float + cash payments today.
pub async fn close(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(input): Json<CloseInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Pos, Permission::Validate)?;
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");

    let sess = sqlx::query(
        "SELECT till_id, CAST(opening_float AS TEXT) AS opening_float, date(opened_at) AS open_date
         FROM till_sessions WHERE id = ?1 AND closed_at IS NULL",
    )
    .bind(id.to_string())
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| bad())?
    .ok_or(ApiError(StatusCode::NOT_FOUND, "no open session"))?;

    // Expected = float + today's cash payments (ModeReglement is_cash).
    let cash: Option<String> = sqlx::query_scalar(
        "SELECT CAST(COALESCE(SUM(p.amount),0) AS TEXT) FROM payments p
         JOIN payment_modes m ON m.id = p.mode_id
         WHERE m.is_cash = 1 AND p.voided_at IS NULL AND p.date = ?1",
    )
    .bind(sess.get::<&str, _>("open_date"))
    .fetch_one(&state.pool)
    .await
    .map_err(|_| bad())?;
    let float: Decimal = sess
        .get::<&str, _>("opening_float")
        .parse()
        .unwrap_or_default();
    let cash_amt: Decimal = cash.and_then(|s| s.parse().ok()).unwrap_or_default();
    let expected = float + cash_amt;
    let gap = input.counted - expected;

    sqlx::query(
        "UPDATE till_sessions SET closed_at=datetime('now'), closing_counted=?1, closing_expected=?2
         WHERE id=?3",
    )
    .bind(input.counted.to_string())
    .bind(expected.to_string())
    .bind(id.to_string())
    .execute(&state.pool)
    .await
    .map_err(|_| bad())?;

    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Update,
        "till_session",
        Some(id),
        serde_json::json!({
            "expected": expected.to_string(),
            "counted": input.counted.to_string(),
            "gap": gap.to_string(),
        }),
    )
    .await;

    Ok(Json(serde_json::json!({
        "expected": expected.to_string(),
        "counted": input.counted.to_string(),
        "gap": gap.to_string(),
    })))
}
