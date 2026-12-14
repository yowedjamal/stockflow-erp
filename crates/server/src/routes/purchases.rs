//! Purchasing — supplier orders (commande fournisseur) and goods receipts.
//! Replaces the legacy Appro/CommandeFourn + BonEntree windows: one PO, then a
//! reception that posts `receipt` stock movements and updates balances.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use best_domain::{AuditAction, Module, Permission};
use rust_decimal::Decimal;
use serde::Deserialize;
use sqlx::{FromRow, Row};
use uuid::Uuid;

use super::shared::{next_number, to_json};
use crate::audit;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

#[derive(FromRow, serde::Serialize)]
pub struct PoRow {
    id: String,
    number: String,
    date: String,
    status: String,
    total: String,
    supplier_name: String,
}

pub async fn list(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<PoRow>>, ApiError> {
    auth.require(Module::Purchasing, Permission::Read)?;
    let rows = sqlx::query_as::<_, PoRow>(
        "SELECT po.id, po.number, po.date, po.status, CAST(po.total AS TEXT) AS total,
                s.name AS supplier_name
         FROM purchase_orders po JOIN suppliers s ON s.id = po.supplier_id
         ORDER BY po.date DESC, po.number DESC LIMIT 500",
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
    auth.require(Module::Purchasing, Permission::Read)?;
    let po = sqlx::query(
        "SELECT po.*, s.name AS supplier_name FROM purchase_orders po
         JOIN suppliers s ON s.id = po.supplier_id WHERE po.id = ?1",
    )
    .bind(id.to_string())
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
    .ok_or(ApiError(StatusCode::NOT_FOUND, "purchase order not found"))?;
    let lines = sqlx::query(
        "SELECT id, product_id, label, CAST(quantity AS TEXT) AS quantity,
                CAST(unit_cost AS TEXT) AS unit_cost, sort
         FROM purchase_order_lines WHERE po_id = ?1 ORDER BY sort",
    )
    .bind(id.to_string())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(serde_json::json!({
        "order": to_json(&po),
        "lines": lines.iter().map(to_json).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize)]
pub struct PoLineInput {
    product_id: Uuid,
    label: String,
    quantity: Decimal,
    unit_cost: Decimal,
}

#[derive(Deserialize)]
pub struct PoInput {
    supplier_id: Uuid,
    date: String,
    lines: Vec<PoLineInput>,
}

pub async fn create(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<PoInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Purchasing, Permission::Create)?;
    if input.lines.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "order needs at least one line",
        ));
    }
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let mut tx = state.pool.begin().await.map_err(|_| bad())?;

    let year = &input.date[..4.min(input.date.len())];
    let seq = next_number(&mut tx, "purchase_order", "CF", year).await?;
    let number = format!("CF{:08}", seq);
    let id = Uuid::new_v4();
    let total: Decimal = input.lines.iter().map(|l| l.quantity * l.unit_cost).sum();

    sqlx::query(
        "INSERT INTO purchase_orders (id, number, supplier_id, status, date, total, created_by)
         VALUES (?1, ?2, ?3, 'open', ?4, ?5, ?6)",
    )
    .bind(id.to_string())
    .bind(&number)
    .bind(input.supplier_id.to_string())
    .bind(&input.date)
    .bind(total.to_string())
    .bind(auth.user.id.to_string())
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;

    for (i, l) in input.lines.iter().enumerate() {
        sqlx::query(
            "INSERT INTO purchase_order_lines (id, po_id, product_id, label, quantity, unit_cost, sort)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(id.to_string())
        .bind(l.product_id.to_string())
        .bind(&l.label)
        .bind(l.quantity.to_string())
        .bind(l.unit_cost.to_string())
        .bind(i as i64)
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;
    }
    tx.commit().await.map_err(|_| bad())?;

    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "purchase_order",
        Some(id),
        serde_json::json!({"number": number}),
    )
    .await;
    Ok(Json(
        serde_json::json!({"id": id, "number": number, "total": total}),
    ))
}

/// PO → goods receipt: creates the BR document, posts `receipt` stock
/// movements and updates stock_levels — the legacy BonEntree validation.
pub async fn receive(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Purchasing, Permission::Validate)?;
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let mut tx = state.pool.begin().await.map_err(|_| bad())?;

    let po = sqlx::query("SELECT supplier_id, status FROM purchase_orders WHERE id = ?1")
        .bind(id.to_string())
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| bad())?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "purchase order not found"))?;
    if po.get::<&str, _>("status") == "received" {
        return Err(ApiError(StatusCode::CONFLICT, "already received"));
    }

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let seq = next_number(&mut tx, "goods_receipt", "BR", &today[..4]).await?;
    let gr_number = format!("BR{:08}", seq);
    let gr_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO goods_receipts (id, number, supplier_id, date, status)
         VALUES (?1, ?2, ?3, ?4, 'received')",
    )
    .bind(gr_id.to_string())
    .bind(&gr_number)
    .bind(po.get::<&str, _>("supplier_id"))
    .bind(&today)
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;

    let lines = sqlx::query(
        "SELECT product_id, CAST(quantity AS TEXT) AS quantity, CAST(unit_cost AS TEXT) AS unit_cost
         FROM purchase_order_lines WHERE po_id = ?1 ORDER BY sort",
    )
    .bind(id.to_string())
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| bad())?;

    for l in &lines {
        let pid: &str = l.get("product_id");
        let qty: Decimal = l.get::<&str, _>("quantity").parse().unwrap_or_default();
        let cost: Decimal = l.get::<&str, _>("unit_cost").parse().unwrap_or_default();
        sqlx::query(
            "INSERT INTO goods_receipt_lines (id, receipt_id, product_id, quantity, unit_cost)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(gr_id.to_string())
        .bind(pid)
        .bind(l.get::<&str, _>("quantity"))
        .bind(l.get::<&str, _>("unit_cost"))
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;
        sqlx::query(
            "INSERT INTO stock_movements (id, product_id, kind, quantity, document_type, document_id, recorded_by)
             VALUES (?1, ?2, 'receipt', ?3, 'goods_receipt', ?4, ?5)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(pid)
        .bind(qty.to_string())
        .bind(gr_id.to_string())
        .bind(auth.user.id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;
        sqlx::query(
            "INSERT INTO stock_levels (product_id, physical) VALUES (?1, ?2)
             ON CONFLICT (product_id) DO UPDATE SET physical = physical + ?2",
        )
        .bind(pid)
        .bind(qty.to_string())
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;
        // Track the last purchase cost on the product card.
        if cost > Decimal::ZERO {
            sqlx::query("UPDATE products SET purchase_price = ?1 WHERE id = ?2")
                .bind(cost.to_string())
                .bind(pid)
                .execute(&mut *tx)
                .await
                .map_err(|_| bad())?;
        }
    }

    sqlx::query("UPDATE purchase_orders SET status='received' WHERE id=?1")
        .bind(id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;
    tx.commit().await.map_err(|_| bad())?;

    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "goods_receipt",
        Some(gr_id),
        serde_json::json!({"number": gr_number, "from_po": id}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": gr_id, "number": gr_number})))
}

/// Cancel an open (not yet received) purchase order.
pub async fn cancel(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Purchasing, Permission::Delete)?;
    let n =
        sqlx::query("UPDATE purchase_orders SET status='cancelled' WHERE id=?1 AND status='open'")
            .bind(id.to_string())
            .execute(&state.pool)
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
            .rows_affected();
    if n == 0 {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "order not found or already received",
        ));
    }
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Void,
        "purchase_order",
        Some(id),
        serde_json::json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(FromRow, serde::Serialize)]
pub struct GrRow {
    id: String,
    number: String,
    date: String,
    status: String,
    supplier_name: Option<String>,
}

pub async fn list_receipts(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<GrRow>>, ApiError> {
    auth.require(Module::Purchasing, Permission::Read)?;
    let rows = sqlx::query_as::<_, GrRow>(
        "SELECT g.id, g.number, g.date, g.status, s.name AS supplier_name
         FROM goods_receipts g LEFT JOIN suppliers s ON s.id = g.supplier_id
         ORDER BY g.date DESC, g.number DESC LIMIT 500",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(rows))
}
