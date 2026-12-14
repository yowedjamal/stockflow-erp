//! Finances — receipts journal (payments across invoices), expenses and
//! payment modes. Read-mostly views replacing the legacy REGLEMENT/Bordereau
//! and DEPENSE/CHARGE windows.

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
pub struct PaymentRow {
    id: String,
    number: String,
    date: String,
    amount: String,
    invoice_number: String,
    client_name: String,
    mode_name: String,
}

/// All receipts, newest first — joins so the grid shows names, not ids.
pub async fn list_payments(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<PaymentRow>>, ApiError> {
    auth.require(Module::Payments, Permission::Read)?;
    let rows = sqlx::query_as::<_, PaymentRow>(
        "SELECT p.id, p.number, p.date, CAST(p.amount AS TEXT) AS amount,
                i.number AS invoice_number, c.name AS client_name,
                m.name AS mode_name
         FROM payments p
         JOIN invoices i ON i.id = p.invoice_id
         JOIN clients c ON c.id = i.client_id
         JOIN payment_modes m ON m.id = p.mode_id
         WHERE p.voided_at IS NULL
         ORDER BY p.date DESC, p.number DESC LIMIT 500",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}

#[derive(FromRow, serde::Serialize)]
pub struct PaymentModeRow {
    id: String,
    name: String,
    is_cash: i64,
}

/// Payment modes — needed by the "Encaisser" dialog (was MODREG table).
pub async fn payment_modes(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<PaymentModeRow>>, ApiError> {
    auth.require(Module::Payments, Permission::Read)?;
    let rows = sqlx::query_as::<_, PaymentModeRow>(
        "SELECT id, name, is_cash FROM payment_modes ORDER BY is_cash DESC, name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}

#[derive(FromRow, serde::Serialize)]
pub struct ExpenseRow {
    id: String,
    date: String,
    label: String,
    amount: String,
    charge_name: Option<String>,
}

pub async fn list_expenses(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<ExpenseRow>>, ApiError> {
    auth.require(Module::Finance, Permission::Read)?;
    let rows = sqlx::query_as::<_, ExpenseRow>(
        "SELECT e.id, e.date, e.label, CAST(e.amount AS TEXT) AS amount,
                t.name AS charge_name
         FROM expenses e LEFT JOIN charge_types t ON t.id = e.charge_type_id
         ORDER BY e.date DESC LIMIT 500",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
pub struct ExpenseInput {
    date: String,
    label: String,
    amount: Decimal,
    charge_type_id: Option<String>, // charge_types use text ids ("ct-loyer")
}

/// Record an expense — also writes the treasury outflow so the cash journal
/// stays consistent (the legacy app wrote DEPENSE + TRESORERIE separately).
pub async fn create_expense(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<ExpenseInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Finance, Permission::Create)?;
    if input.label.trim().is_empty() || input.amount <= Decimal::ZERO {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "label and a positive amount are required",
        ));
    }
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let mut tx = state.pool.begin().await.map_err(|_| bad())?;
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO expenses (id, date, label, amount, source_id, charge_type_id, recorded_by)
         VALUES (?1, ?2, ?3, ?4, 'fs-cash', ?5, ?6)",
    )
    .bind(id.to_string())
    .bind(&input.date)
    .bind(&input.label)
    .bind(input.amount.to_string())
    .bind(input.charge_type_id.map(|c| c.to_string()))
    .bind(auth.user.id.to_string())
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;
    sqlx::query(
        "INSERT INTO treasury_operations (id, date, label, amount, source_id, recorded_by)
         VALUES (?1, ?2, ?3, ?4, 'fs-cash', ?5)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&input.date)
    .bind(format!("Dépense — {}", input.label))
    .bind((-input.amount).to_string())
    .bind(auth.user.id.to_string())
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;
    tx.commit().await.map_err(|_| bad())?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "expense",
        Some(id),
        serde_json::json!({"label": input.label, "amount": input.amount.to_string()}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": id})))
}

#[derive(FromRow, serde::Serialize)]
pub struct ChargeTypeRow {
    id: String,
    name: String,
}

pub async fn charge_types(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<ChargeTypeRow>>, ApiError> {
    auth.require(Module::Finance, Permission::Read)?;
    let rows =
        sqlx::query_as::<_, ChargeTypeRow>("SELECT id, name FROM charge_types ORDER BY name")
            .fetch_all(&state.pool)
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}
