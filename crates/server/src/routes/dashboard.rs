//! Home dashboard — one call returns everything the landing screen shows.
//! Sections are only included when the user may read the matching module.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use best_domain::{Module, Permission};
use chrono::{Datelike, Duration, Utc};
use serde_json::{json, Value};
use sqlx::SqlitePool;

use super::shared::to_json;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

fn db<E>(_: E) -> ApiError {
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error")
}

// Credit notes are stored with negative totals — ABS avoids double-negating.
const SIGNED_TTC: &str =
    "CASE WHEN is_credit_note = 1 THEN -ABS(total_ttc) ELSE ABS(total_ttc) END";

async fn sum_between(pool: &SqlitePool, from: &str, to: &str) -> Result<f64, ApiError> {
    sqlx::query_scalar(&format!(
        "SELECT CAST(COALESCE(SUM({SIGNED_TTC}), 0) AS REAL) FROM invoices
         WHERE status != 'voided' AND date >= ?1 AND date <= ?2"
    ))
    .bind(from)
    .bind(to)
    .fetch_one(pool)
    .await
    .map_err(db)
}

async fn count_between(pool: &SqlitePool, from: &str, to: &str) -> Result<i64, ApiError> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM invoices
         WHERE status != 'voided' AND is_credit_note = 0 AND date >= ?1 AND date <= ?2",
    )
    .bind(from)
    .bind(to)
    .fetch_one(pool)
    .await
    .map_err(db)
}

pub async fn get(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Value>, ApiError> {
    let pool = &state.pool;
    // Benin is UTC+1, no DST.
    let now = Utc::now() + Duration::hours(1);
    let today = now.date_naive();
    let fmt = |d: chrono::NaiveDate| d.format("%Y-%m-%d").to_string();
    let today_s = fmt(today);
    let month_start = fmt(today.with_day0(0).unwrap_or(today));
    let prev_end = today.with_day0(0).unwrap_or(today) - Duration::days(1);
    let prev_start = fmt(prev_end.with_day0(0).unwrap_or(prev_end));
    let prev_end = fmt(prev_end);

    let mut out = json!({ "date": today_s });

    if auth.require(Module::Sales, Permission::Read).is_ok() {
        let mut days = Vec::new();
        for back in (0..7).rev() {
            let d = fmt(today - Duration::days(back));
            days.push(json!({ "date": d, "total": sum_between(pool, &d, &d).await? }));
        }
        let top = sqlx::query(
            "SELECT l.label AS label,
                    CAST(SUM(l.quantity * l.unit_price - l.discount) AS TEXT) AS total,
                    CAST(SUM(l.quantity) AS TEXT) AS quantity
             FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id
             WHERE i.status != 'voided' AND i.is_credit_note = 0 AND i.date >= ?1
             GROUP BY l.label ORDER BY SUM(l.quantity * l.unit_price - l.discount) DESC LIMIT 5",
        )
        .bind(&month_start)
        .fetch_all(pool)
        .await
        .map_err(db)?;
        let recent = sqlx::query(
            "SELECT i.number AS number, c.name AS client, i.date AS date, i.status AS status,
                    i.is_credit_note AS is_credit_note, CAST(i.total_ttc AS TEXT) AS total_ttc
             FROM invoices i JOIN clients c ON c.id = i.client_id
             ORDER BY i.created_at DESC LIMIT 6",
        )
        .fetch_all(pool)
        .await
        .map_err(db)?;
        // Net position per invoice = net_a_payer - payments - linked credit
        // notes. rest > 0: still to collect; rest < 0: the client over-paid a
        // cancelled invoice → we owe them a refund (trop-perçu).
        let (owed, owed_count, to_refund): (f64, i64, f64) = sqlx::query_as(
            "SELECT CAST(COALESCE(SUM(CASE WHEN rest > 0.5 THEN rest END), 0) AS REAL),
                    COALESCE(SUM(CASE WHEN rest > 0.5 THEN 1 END), 0),
                    CAST(COALESCE(SUM(CASE WHEN rest < -0.5 THEN -rest END), 0) AS REAL)
             FROM (
                SELECT i.net_a_payer
                    - COALESCE((SELECT SUM(p.amount) FROM payments p
                           WHERE p.invoice_id = i.id AND p.voided_at IS NULL), 0)
                    - COALESCE((SELECT SUM(ABS(a.net_a_payer)) FROM invoices a
                           WHERE a.credit_note_of = i.id AND a.status != 'voided'), 0) AS rest
                FROM invoices i
                WHERE i.status != 'voided' AND i.is_credit_note = 0
             )",
        )
        .fetch_one(pool)
        .await
        .map_err(db)?;
        let overdue: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM installments WHERE paid_at IS NULL AND due_date < ?1",
        )
        .bind(&today_s)
        .fetch_one(pool)
        .await
        .map_err(db)?;
        let drafts: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM invoices WHERE status = 'draft' AND is_credit_note = 0",
        )
        .fetch_one(pool)
        .await
        .map_err(db)?;
        out["sales"] = json!({
            "today": sum_between(pool, &today_s, &today_s).await?,
            "today_count": count_between(pool, &today_s, &today_s).await?,
            "month": sum_between(pool, &month_start, &today_s).await?,
            "month_count": count_between(pool, &month_start, &today_s).await?,
            "prev_month": sum_between(pool, &prev_start, &prev_end).await?,
            "owed": owed,
            "owed_count": owed_count,
            "to_refund": to_refund,
            "overdue_installments": overdue,
            "drafts": drafts,
            "last_7_days": days,
            "top_products": top.iter().map(to_json).collect::<Vec<_>>(),
            "recent_invoices": recent.iter().map(to_json).collect::<Vec<_>>(),
        });
    }

    if auth.require(Module::Stock, Permission::Read).is_ok() {
        let low = sqlx::query(
            "SELECT p.name AS name, CAST(sl.physical AS TEXT) AS physical,
                    CAST(p.reorder_level AS TEXT) AS reorder_level
             FROM products p JOIN stock_levels sl ON sl.product_id = p.id
             WHERE p.is_active = 1 AND p.reorder_level > 0 AND sl.physical <= p.reorder_level
             ORDER BY sl.physical - p.reorder_level LIMIT 5",
        )
        .fetch_all(pool)
        .await
        .map_err(db)?;
        let low_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM products p JOIN stock_levels sl ON sl.product_id = p.id
             WHERE p.is_active = 1 AND p.reorder_level > 0 AND sl.physical <= p.reorder_level",
        )
        .fetch_one(pool)
        .await
        .map_err(db)?;
        out["stock"] =
            json!({ "low_count": low_count, "low": low.iter().map(to_json).collect::<Vec<_>>() });
    }

    let clients: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM clients WHERE is_active = 1")
        .fetch_one(pool)
        .await
        .map_err(db)?;
    let products: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM products WHERE is_active = 1")
        .fetch_one(pool)
        .await
        .map_err(db)?;
    let fiscal: Option<i64> = sqlx::query_scalar("SELECT enabled FROM fiscal_settings LIMIT 1")
        .fetch_optional(pool)
        .await
        .map_err(db)?;
    out["counts"] = json!({ "clients": clients, "products": products });
    out["fiscal_enabled"] = json!(fiscal.unwrap_or(0) == 1);
    Ok(Json(out))
}
