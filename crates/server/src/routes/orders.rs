use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use best_domain::{
    compute_invoice_totals, compute_line_tax, AuditAction, Module, Permission, TaxGroup,
};
use rust_decimal::Decimal;
use serde::Deserialize;
use sqlx::{FromRow, Row};
use uuid::Uuid;

use super::shared::{next_number, to_json};
use crate::audit;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

#[derive(FromRow, serde::Serialize)]
pub struct OrderRow {
    id: String,
    number: String,
    client_id: String,
    status: String,
    date: String,
}

pub async fn list(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<OrderRow>>, ApiError> {
    auth.require(Module::Sales, Permission::Read)?;
    let rows = sqlx::query_as::<_, OrderRow>(
        "SELECT id, number, client_id, status, date FROM orders ORDER BY date DESC LIMIT 500",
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
    let o = sqlx::query(
        "SELECT o.*, c.name AS client_name FROM orders o
         LEFT JOIN clients c ON c.id = o.client_id WHERE o.id = ?1",
    )
    .bind(id.to_string())
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
    .ok_or(ApiError(StatusCode::NOT_FOUND, "order not found"))?;
    let lines = sqlx::query(
        "SELECT id, product_id, label, CAST(quantity AS TEXT) AS quantity,
                CAST(unit_price AS TEXT) AS unit_price, CAST(discount AS TEXT) AS discount,
                tax_group, sort
         FROM order_lines WHERE order_id = ?1 ORDER BY sort",
    )
    .bind(id.to_string())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(serde_json::json!({
        "order": to_json(&o),
        "lines": lines.iter().map(to_json).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize)]
pub struct ToInvoiceInput {
    type_prefix: Option<String>, // defaults "FA"
    aib_applies: Option<bool>,
}

/// Order → invoice: the legacy Commandes→Facture transition. Copies lines,
/// computes fiscal totals, issues stock, marks the order invoiced.
pub async fn to_invoice(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(input): Json<ToInvoiceInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Sales, Permission::Create)?;
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let mut tx = state.pool.begin().await.map_err(|_| bad())?;

    let order = sqlx::query("SELECT client_id, status FROM orders WHERE id = ?1")
        .bind(id.to_string())
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| bad())?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "order not found"))?;
    if order.get::<&str, _>("status") == "invoiced" {
        return Err(ApiError(StatusCode::CONFLICT, "already invoiced"));
    }

    let lines = sqlx::query(
        "SELECT product_id, label, CAST(quantity AS TEXT) AS quantity,
                CAST(unit_price AS TEXT) AS unit_price, CAST(discount AS TEXT) AS discount, tax_group
         FROM order_lines WHERE order_id = ?1 ORDER BY sort",
    )
    .bind(id.to_string())
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| bad())?;
    if lines.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, "order has no lines"));
    }

    let prefix = input.type_prefix.unwrap_or_else(|| "FA".into());
    let type_row = sqlx::query("SELECT id FROM invoice_types WHERE prefix = ?1")
        .bind(&prefix)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| bad())?
        .ok_or(ApiError(StatusCode::BAD_REQUEST, "unknown invoice type"))?;
    let type_id: String = type_row.get("id");

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let seq = next_number(&mut tx, "invoice", &prefix, &today[..4]).await?;
    let number = format!("{}{:08}", prefix, seq);

    let parse_g =
        |s: &str| serde_json::from_str::<TaxGroup>(&format!("\"{s}\"")).unwrap_or(TaxGroup::B);
    let line_taxes: Vec<_> = lines
        .iter()
        .map(|l| {
            let qty: Decimal = l.get::<&str, _>("quantity").parse().unwrap_or_default();
            let pu: Decimal = l.get::<&str, _>("unit_price").parse().unwrap_or_default();
            let d: Decimal = l.get::<&str, _>("discount").parse().unwrap_or_default();
            compute_line_tax(parse_g(l.get("tax_group")), qty, pu, d)
        })
        .collect();
    let totals = compute_invoice_totals(&line_taxes, input.aib_applies.unwrap_or(true));

    let inv_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO invoices (id, number, type_id, client_id, order_id, date, status,
            aib_applies, total_ht, total_vat, total_ttc, aib, net_a_payer, created_by)
         VALUES (?1,?2,?3,?4,?5,?6,'confirmed',?7,?8,?9,?10,?11,?12,?13)",
    )
    .bind(inv_id.to_string())
    .bind(&number)
    .bind(&type_id)
    .bind(order.get::<&str, _>("client_id"))
    .bind(id.to_string())
    .bind(&today)
    .bind(input.aib_applies.unwrap_or(true) as i64)
    .bind(totals.total_ht.to_string())
    .bind(totals.total_vat.to_string())
    .bind(totals.total_ttc.to_string())
    .bind(totals.aib.to_string())
    .bind(totals.net_a_payer.to_string())
    .bind(auth.user.id.to_string())
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;

    for (i, (l, t)) in lines.iter().zip(&line_taxes).enumerate() {
        let line_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO invoice_lines (id, invoice_id, product_id, label, quantity,
                unit_price, discount, tax_group, sort)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        )
        .bind(line_id.to_string())
        .bind(inv_id.to_string())
        .bind(l.get::<Option<&str>, _>("product_id"))
        .bind(l.get::<&str, _>("label"))
        .bind(t.quantity.to_string())
        .bind(t.unit_price.to_string())
        .bind(t.discount.to_string())
        .bind(l.get::<&str, _>("tax_group"))
        .bind(i as i64)
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;

        if let Some(pid) = l.get::<Option<&str>, _>("product_id") {
            sqlx::query(
                "INSERT INTO stock_movements (id, product_id, kind, quantity, document_type, document_id, recorded_by)
                 VALUES (?1, ?2, 'issue', ?3, 'invoice', ?4, ?5)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(pid)
            .bind((-t.quantity).to_string())
            .bind(inv_id.to_string())
            .bind(auth.user.id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(|_| bad())?;
            sqlx::query(
                "INSERT INTO stock_levels (product_id, physical) VALUES (?1, ?2)
                 ON CONFLICT (product_id) DO UPDATE SET physical = physical + ?2",
            )
            .bind(pid)
            .bind((-t.quantity).to_string())
            .execute(&mut *tx)
            .await
            .map_err(|_| bad())?;
        }
    }

    sqlx::query("UPDATE orders SET status='invoiced' WHERE id=?1")
        .bind(id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;
    tx.commit().await.map_err(|_| bad())?;

    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "invoice",
        Some(inv_id),
        serde_json::json!({"number": number, "from_order": id}),
    )
    .await;
    Ok(Json(
        serde_json::json!({"id": inv_id, "number": number, "totals": totals}),
    ))
}

/// Order → delivery note (bon de livraison). Copies lines without prices.
pub async fn to_delivery(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Sales, Permission::Create)?;
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let mut tx = state.pool.begin().await.map_err(|_| bad())?;

    let order = sqlx::query("SELECT client_id, status FROM orders WHERE id = ?1")
        .bind(id.to_string())
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| bad())?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "order not found"))?;

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let seq = next_number(&mut tx, "delivery", "BL", &today[..4]).await?;
    let number = format!("BL{:08}", seq); // evidence: ETAT_Bon_livraison*
    let dn_id = Uuid::new_v4();

    sqlx::query(
        "INSERT INTO delivery_notes (id, number, order_id, client_id, date, status, created_by)
         VALUES (?1,?2,?3,?4,?5,'draft',?6)",
    )
    .bind(dn_id.to_string())
    .bind(&number)
    .bind(id.to_string())
    .bind(order.get::<&str, _>("client_id"))
    .bind(&today)
    .bind(auth.user.id.to_string())
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;

    let lines = sqlx::query(
        "SELECT product_id, label, CAST(quantity AS TEXT) AS quantity
         FROM order_lines WHERE order_id = ?1 ORDER BY sort",
    )
    .bind(id.to_string())
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| bad())?;
    for (i, l) in lines.iter().enumerate() {
        sqlx::query(
            "INSERT INTO delivery_note_lines (id, note_id, product_id, label, quantity, sort)
             VALUES (?1,?2,?3,?4,?5,?6)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(dn_id.to_string())
        .bind(l.get::<Option<&str>, _>("product_id"))
        .bind(l.get::<&str, _>("label"))
        .bind(l.get::<&str, _>("quantity"))
        .bind(i as i64)
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;
    }

    sqlx::query("UPDATE orders SET status='delivered' WHERE id=?1 AND status='open'")
        .bind(id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;
    tx.commit().await.map_err(|_| bad())?;

    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "delivery_note",
        Some(dn_id),
        serde_json::json!({"number": number}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": dn_id, "number": number})))
}
