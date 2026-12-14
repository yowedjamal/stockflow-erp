use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use best_domain::{compute_line_tax, AuditAction, Module, Permission, TaxGroup};
use rust_decimal::Decimal;
use serde::Deserialize;
use sqlx::{FromRow, Row};
use uuid::Uuid;

use super::shared::{next_number, to_json};
use crate::audit;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

#[derive(FromRow, serde::Serialize)]
pub struct QuoteRow {
    id: String,
    number: String,
    client_id: String,
    date: String,
    status: String,
    total_ttc: String,
}

pub async fn list(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<QuoteRow>>, ApiError> {
    auth.require(Module::Sales, Permission::Read)?;
    let rows = sqlx::query_as::<_, QuoteRow>(
        "SELECT id, number, client_id, date, status, CAST(total_ttc AS TEXT) AS total_ttc
         FROM quotes ORDER BY date DESC, number DESC LIMIT 500",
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
    let q = sqlx::query(
        "SELECT q.*, c.name AS client_name FROM quotes q
         LEFT JOIN clients c ON c.id = q.client_id WHERE q.id = ?1",
    )
    .bind(id.to_string())
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
    .ok_or(ApiError(StatusCode::NOT_FOUND, "quote not found"))?;
    let lines = sqlx::query(
        "SELECT id, product_id, label, CAST(quantity AS TEXT) AS quantity,
                CAST(unit_price AS TEXT) AS unit_price, CAST(discount AS TEXT) AS discount
         FROM quote_lines WHERE quote_id = ?1 ORDER BY rowid",
    )
    .bind(id.to_string())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(serde_json::json!({
        "quote": to_json(&q),
        "lines": lines.iter().map(to_json).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize)]
pub struct QuoteLineInput {
    product_id: Option<Uuid>,
    label: String,
    quantity: Decimal,
    unit_price: Decimal,
    discount: Option<Decimal>,
    tax_group: Option<TaxGroup>,
}

#[derive(Deserialize)]
pub struct QuoteInput {
    client_id: Uuid,
    date: String,
    lines: Vec<QuoteLineInput>,
}

pub async fn create(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<QuoteInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Sales, Permission::Create)?;
    if input.lines.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "quote needs at least one line",
        ));
    }
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let mut tx = state.pool.begin().await.map_err(|_| bad())?;

    let year = &input.date[..4.min(input.date.len())];
    let seq = next_number(&mut tx, "quote", "DV", year).await?;
    let number = format!("DV{:08}", seq); // was Devis.NumDevis

    let id = Uuid::new_v4();
    let mut total = Decimal::ZERO;
    for l in &input.lines {
        let t = compute_line_tax(
            l.tax_group.unwrap_or(TaxGroup::B),
            l.quantity,
            l.unit_price,
            l.discount.unwrap_or_default(),
        );
        total += t.total_ttc;
    }

    sqlx::query(
        "INSERT INTO quotes (id, number, client_id, date, status, total_ttc)
         VALUES (?1, ?2, ?3, ?4, 'draft', ?5)",
    )
    .bind(id.to_string())
    .bind(&number)
    .bind(input.client_id.to_string())
    .bind(&input.date)
    .bind(total.to_string())
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;

    for l in &input.lines {
        sqlx::query(
            "INSERT INTO quote_lines (id, quote_id, product_id, label, quantity, unit_price, discount)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(id.to_string())
        .bind(l.product_id.map(|p| p.to_string()))
        .bind(&l.label)
        .bind(l.quantity.to_string())
        .bind(l.unit_price.to_string())
        .bind(l.discount.unwrap_or_default().to_string())
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;
    }
    tx.commit().await.map_err(|_| bad())?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "quote",
        Some(id),
        serde_json::json!({"number": number}),
    )
    .await;
    Ok(Json(
        serde_json::json!({"id": id, "number": number, "total_ttc": total.to_string()}),
    ))
}

/// Convert a quote into an order — the legacy flow Devis → Commandes/LigneCde.
pub async fn to_order(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Sales, Permission::Create)?;
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let mut tx = state.pool.begin().await.map_err(|_| bad())?;

    let q = sqlx::query("SELECT client_id, date, status FROM quotes WHERE id = ?1")
        .bind(id.to_string())
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| bad())?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "quote not found"))?;
    if q.get::<&str, _>("status") == "voided" {
        return Err(ApiError(StatusCode::CONFLICT, "voided quote"));
    }

    let date: String = q.get("date");
    let year = &date[..4.min(date.len())];
    let seq = next_number(&mut tx, "order", "CD", year).await?;
    let number = format!("CD{:08}", seq); // was Commandes.NumCommande
    let order_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO orders (id, number, client_id, quote_id, status, date)
         VALUES (?1, ?2, ?3, ?4, 'open', ?5)",
    )
    .bind(order_id.to_string())
    .bind(&number)
    .bind(q.get::<&str, _>("client_id"))
    .bind(id.to_string())
    .bind(&date)
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;

    // Copy quote lines → order lines (LigneDevis → LigneCde)
    let qlines = sqlx::query(
        "SELECT product_id, label, CAST(quantity AS TEXT) AS quantity,
                CAST(unit_price AS TEXT) AS unit_price, CAST(discount AS TEXT) AS discount
         FROM quote_lines WHERE quote_id = ?1 ORDER BY rowid",
    )
    .bind(id.to_string())
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| bad())?;
    for (i, l) in qlines.iter().enumerate() {
        sqlx::query(
            "INSERT INTO order_lines (id, order_id, product_id, label, quantity, unit_price, discount, sort)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(order_id.to_string())
        .bind(l.get::<Option<&str>, _>("product_id"))
        .bind(l.get::<&str, _>("label"))
        .bind(l.get::<&str, _>("quantity"))
        .bind(l.get::<&str, _>("unit_price"))
        .bind(l.get::<&str, _>("discount"))
        .bind(i as i64)
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;
    }

    sqlx::query("UPDATE quotes SET status = 'confirmed' WHERE id = ?1")
        .bind(id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;

    tx.commit().await.map_err(|_| bad())?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "order",
        Some(order_id),
        serde_json::json!({"number": number, "from_quote": id}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": order_id, "number": number})))
}
