use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use best_domain::{Module, Permission};
use serde::Deserialize;

use super::shared::to_json;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct PeriodQuery {
    from: Option<String>, // YYYY-MM-DD
    to: Option<String>,
}

/// Sales journal — ETAT_Journalfac / JournalDesventes.
pub async fn sales_journal(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<PeriodQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Reports, Permission::Read)?;
    let (from, to) = bounds(&q);
    let rows = sqlx::query(
        "SELECT i.date, i.number, c.name AS client, i.is_credit_note,
                CAST(i.total_ht AS TEXT) AS total_ht, CAST(i.total_vat AS TEXT) AS total_vat,
                CAST(i.total_ttc AS TEXT) AS total_ttc, CAST(i.aib AS TEXT) AS aib,
                CAST(i.net_a_payer AS TEXT) AS net_a_payer,
                (SELECT fc.status FROM fiscal_certifications fc
                 WHERE fc.invoice_id = i.id ORDER BY fc.requested_at DESC LIMIT 1) AS fiscal_status
         FROM invoices i JOIN clients c ON c.id = i.client_id
         WHERE i.status != 'voided' AND i.date >= ?1 AND i.date <= ?2
         ORDER BY i.date, i.number",
    )
    .bind(from)
    .bind(to)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(
        serde_json::json!({"rows": rows.iter().map(to_json).collect::<Vec<_>>()}),
    ))
}

/// Sales per client — ETAT_Totalfactureclient / TotalfactureparClient.
pub async fn sales_by_client(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<PeriodQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Reports, Permission::Read)?;
    let (from, to) = bounds(&q);
    let rows = sqlx::query(
        "SELECT c.code, c.name, COUNT(i.id) AS invoices,
                CAST(SUM(i.total_ht) AS TEXT) AS total_ht,
                CAST(SUM(i.net_a_payer) AS TEXT) AS net_a_payer
         FROM invoices i JOIN clients c ON c.id = i.client_id
         WHERE i.status != 'voided' AND i.date >= ?1 AND i.date <= ?2
         GROUP BY c.id ORDER BY total_ht DESC",
    )
    .bind(from)
    .bind(to)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(
        serde_json::json!({"rows": rows.iter().map(to_json).collect::<Vec<_>>()}),
    ))
}

/// Sales per product — ETAT_Totalfacturearticle / VenteparArticle.
pub async fn sales_by_product(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<PeriodQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Reports, Permission::Read)?;
    let (from, to) = bounds(&q);
    let rows = sqlx::query(
        "SELECT l.label, CAST(SUM(l.quantity * l.unit_price * (1 - l.discount)) AS TEXT) AS total_ht,
                CAST(SUM(l.quantity) AS TEXT) AS qty
         FROM invoice_lines l
         JOIN invoices i ON i.id = l.invoice_id
         WHERE i.status != 'voided' AND i.is_credit_note = 0 AND i.date >= ?1 AND i.date <= ?2
         GROUP BY l.label ORDER BY qty DESC",
    )
    .bind(from).bind(to)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(
        serde_json::json!({"rows": rows.iter().map(to_json).collect::<Vec<_>>()}),
    ))
}

/// Stock state — ETAT_Etatstock / Etat_de_stock2.
pub async fn stock_state(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Reports, Permission::Read)?;
    let rows = sqlx::query(
        "SELECT p.reference, p.name, p.unit,
                CAST(sl.physical AS TEXT) AS physical,
                CAST(sl.reserved AS TEXT) AS reserved,
                CAST(sl.physical - sl.reserved AS TEXT) AS available,
                CAST(sl.physical * p.cost_price AS TEXT) AS stock_value,
                CASE WHEN sl.physical <= p.alert_threshold THEN 1 ELSE 0 END AS alert
         FROM stock_levels sl JOIN products p ON p.id = sl.product_id
         ORDER BY p.name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(
        serde_json::json!({"rows": rows.iter().map(to_json).collect::<Vec<_>>()}),
    ))
}

/// Stock movement log — JournalDesmouvementsDeStock.
pub async fn stock_journal(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<PeriodQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Reports, Permission::Read)?;
    let (from, to) = bounds(&q);
    let rows = sqlx::query(
        "SELECT m.recorded_at, m.kind, p.reference, p.name,
                CAST(m.quantity AS TEXT) AS quantity, m.document_type, m.document_id
         FROM stock_movements m JOIN products p ON p.id = m.product_id
         WHERE date(m.recorded_at) >= ?1 AND date(m.recorded_at) <= ?2
         ORDER BY m.recorded_at",
    )
    .bind(from)
    .bind(to)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(
        serde_json::json!({"rows": rows.iter().map(to_json).collect::<Vec<_>>()}),
    ))
}

/// Outstanding client receivables — ETAT_Soldeclientpartout.
pub async fn client_balances(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Reports, Permission::Read)?;
    let rows = sqlx::query(
        "SELECT c.code, c.name,
                CAST(SUM(i.net_a_payer) AS TEXT) AS invoiced,
                CAST(COALESCE((SELECT SUM(p.amount) FROM payments p JOIN invoices j ON j.id=p.invoice_id
                               WHERE j.client_id=c.id AND p.voided_at IS NULL),0) AS TEXT) AS paid,
                CAST(SUM(i.net_a_payer) - COALESCE((SELECT SUM(p.amount) FROM payments p JOIN invoices j ON j.id=p.invoice_id
                               WHERE j.client_id=c.id AND p.voided_at IS NULL),0) AS TEXT) AS balance
         FROM invoices i JOIN clients c ON c.id = i.client_id
         WHERE i.status != 'voided'
         GROUP BY c.id HAVING balance != 0 ORDER BY c.name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(
        serde_json::json!({"rows": rows.iter().map(to_json).collect::<Vec<_>>()}),
    ))
}

fn bounds(q: &PeriodQuery) -> (String, String) {
    (
        q.from.clone().unwrap_or_else(|| "0000-01-01".into()),
        q.to.clone().unwrap_or_else(|| "9999-12-31".into()),
    )
}
