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

// ---------- read ----------

#[derive(FromRow, serde::Serialize)]
pub struct InvoiceRow {
    id: String,
    number: String,
    date: String,
    client_id: String,
    status: String,
    total_ttc: String,
    net_a_payer: String,
    is_credit_note: i64,
}

pub async fn list(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<InvoiceRow>>, ApiError> {
    auth.require(Module::Sales, Permission::Read)?;
    let rows = sqlx::query_as::<_, InvoiceRow>(
        "SELECT id, number, date, client_id, status,
                CAST(total_ttc AS TEXT) AS total_ttc, CAST(net_a_payer AS TEXT) AS net_a_payer,
                is_credit_note
         FROM invoices ORDER BY date DESC, number DESC LIMIT 500",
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
    let inv = sqlx::query(
        "SELECT i.*, c.name AS client_name FROM invoices i
         LEFT JOIN clients c ON c.id = i.client_id WHERE i.id = ?1",
    )
    .bind(id.to_string())
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
    .ok_or(ApiError(StatusCode::NOT_FOUND, "invoice not found"))?;

    let lines = sqlx::query(
        "SELECT id, product_id, reference, label,
                CAST(quantity AS TEXT) AS quantity, CAST(unit_price AS TEXT) AS unit_price,
                CAST(discount AS TEXT) AS discount, tax_group, sort
         FROM invoice_lines WHERE invoice_id = ?1 ORDER BY sort",
    )
    .bind(id.to_string())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;

    Ok(Json(serde_json::json!({
        "invoice": to_json(&inv),
        "lines": lines.iter().map(to_json).collect::<Vec<_>>(),
    })))
}

// ---------- create (the core "facture" workflow) ----------

#[derive(Deserialize)]
pub struct InvoiceLineInput {
    product_id: Option<Uuid>,
    label: String,
    quantity: Decimal,
    unit_price: Decimal,
    discount: Option<Decimal>,
    tax_group: Option<TaxGroup>,
}

#[derive(Deserialize)]
pub struct InvoiceInput {
    type_prefix: String, // "FA" — resolves invoice_types + numbering
    client_id: Uuid,
    agent_id: Option<Uuid>,
    date: String, // ISO date
    is_credit_note: Option<bool>,
    credit_note_of: Option<Uuid>,
    aib_applies: Option<bool>,
    lines: Vec<InvoiceLineInput>,
}

/// Create an invoice in ONE transaction — the operation the legacy app
/// spreads across Facture/LigneFac + manual renumbering + journal writes.
/// Numbering: <prefix><year-ish counter>, transaction-safe via number_sequences.
pub async fn create(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<InvoiceInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Sales, Permission::Create)?;
    if input.lines.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "invoice needs at least one line",
        ));
    }
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");

    let mut tx = state.pool.begin().await.map_err(|_| bad())?;

    let type_row = sqlx::query("SELECT id FROM invoice_types WHERE prefix = ?1")
        .bind(&input.type_prefix)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| bad())?
        .ok_or(ApiError(StatusCode::BAD_REQUEST, "unknown invoice type"))?;
    let type_id: String = type_row.get("id");

    let year = &input.date[..4.min(input.date.len())];
    let seq = next_number(&mut tx, "invoice", &input.type_prefix, year).await?;
    let number = format!("{}{:08}", input.type_prefix, seq); // evidence: FA00000098

    // Fiscal math — same columns as the printed normalized invoice.
    let line_taxes: Vec<_> = input
        .lines
        .iter()
        .map(|l| {
            compute_line_tax(
                l.tax_group.unwrap_or(TaxGroup::B),
                l.quantity,
                l.unit_price,
                l.discount.unwrap_or_default(),
            )
        })
        .collect();
    let totals = compute_invoice_totals(&line_taxes, input.aib_applies.unwrap_or(true));

    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO invoices (id, number, type_id, client_id, agent_id, date, status,
            is_credit_note, credit_note_of, aib_applies,
            total_ht, total_vat, total_ttc, aib, net_a_payer, created_by)
         VALUES (?1,?2,?3,?4,?5,?6,'confirmed',?7,?8,?9,?10,?11,?12,?13,?14,?15)",
    )
    .bind(id.to_string())
    .bind(&number)
    .bind(&type_id)
    .bind(input.client_id.to_string())
    .bind(input.agent_id.map(|a| a.to_string()))
    .bind(&input.date)
    .bind(input.is_credit_note.unwrap_or(false) as i64)
    .bind(input.credit_note_of.map(|c| c.to_string()))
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

    for (i, (l, t)) in input.lines.iter().zip(&line_taxes).enumerate() {
        sqlx::query(
            "INSERT INTO invoice_lines (id, invoice_id, product_id, label, quantity,
                unit_price, discount, tax_group, sort)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(id.to_string())
        .bind(l.product_id.map(|p| p.to_string()))
        .bind(&l.label)
        .bind(t.quantity.to_string())
        .bind(t.unit_price.to_string())
        .bind(t.discount.to_string())
        .bind(
            serde_json::to_string(&t.tax_group)
                .unwrap_or("\"B\"".into())
                .trim_matches('"')
                .to_string(),
        )
        .bind(i as i64)
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;

        // Stock issue per line — replaces the legacy SortieStock + MvtStock
        // double-write: one ledger, linked to the source document.
        if let Some(pid) = l.product_id {
            sqlx::query(
                "INSERT INTO stock_movements (id, product_id, kind, quantity, document_type, document_id, recorded_by)
                 VALUES (?1, ?2, 'issue', ?3, 'invoice', ?4, ?5)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(pid.to_string())
            .bind((-t.quantity).to_string())
            .bind(id.to_string())
            .bind(auth.user.id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(|_| bad())?;
            sqlx::query(
                "INSERT INTO stock_levels (product_id, physical) VALUES (?1, ?2)
                 ON CONFLICT (product_id) DO UPDATE SET physical = physical + ?2",
            )
            .bind(pid.to_string())
            .bind((-t.quantity).to_string())
            .execute(&mut *tx)
            .await
            .map_err(|_| bad())?;
        }
    }

    tx.commit().await.map_err(|_| bad())?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "invoice",
        Some(id),
        serde_json::json!({"number": number, "net_a_payer": totals.net_a_payer.to_string()}),
    )
    .await;

    Ok(Json(serde_json::json!({
        "id": id, "number": number, "totals": totals,
    })))
}

// ---------- normalize (MECeF certification) ----------

/// Journal + transport a certification request — modern WDMECeF.
/// When fiscal_settings is enabled + has a token, this actually calls the
/// e-MCeF API; otherwise it journals as 'skipped' (legacy Acti=0 behavior).
pub async fn normalize(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Fiscal, Permission::Validate)?;

    let inv = sqlx::query("SELECT status FROM invoices WHERE id = ?1")
        .bind(id.to_string())
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "invoice not found"))?;
    if inv.get::<&str, _>("status") == "voided" {
        return Err(ApiError(StatusCode::CONFLICT, "voided invoice"));
    }

    let result =
        super::fiscal::certify(&state.pool, id, &auth.user.login, &auth.user.id.to_string())
            .await?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::FiscalNormalize,
        "invoice",
        Some(id),
        serde_json::json!({"result": result["status"]}),
    )
    .await;
    Ok(Json(result))
}

// ---------- void (replaces FactureSUPPR tombstone table) ----------

#[derive(Deserialize)]
pub struct VoidInput {
    reason: String,
}

pub async fn void_invoice(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(input): Json<VoidInput>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Sales, Permission::Delete)?;
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let n = sqlx::query(
        "UPDATE invoices SET status='voided', voided_at=datetime('now'), void_reason=?1
         WHERE id=?2 AND status != 'voided'",
    )
    .bind(&input.reason)
    .bind(id.to_string())
    .execute(&state.pool)
    .await
    .map_err(|_| bad())?
    .rows_affected();
    if n == 0 {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "invoice not found or already voided",
        ));
    }
    // If the invoice was certified, cancel it on e-MCeF too.
    super::fiscal::cancel(&state.pool, id).await?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Void,
        "invoice",
        Some(id),
        serde_json::json!({"reason": input.reason}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- payments ----------

#[derive(Deserialize)]
pub struct PaymentInput {
    mode_id: String, // payment_modes use text ids ("pm-cash"), not UUIDs
    amount: Decimal,
    date: String,
    instrument_ref: Option<String>,
    comment: Option<String>,
}

pub async fn add_payment(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(invoice_id): Path<Uuid>,
    Json(input): Json<PaymentInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Payments, Permission::Create)?;
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");

    let mut tx = state.pool.begin().await.map_err(|_| bad())?;
    let pay_id = Uuid::new_v4();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM payments WHERE voided_at IS NULL")
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| bad())?;
    let number = format!("RG{:08}", count + 1); // was Reglement.NumReglement

    sqlx::query(
        "INSERT INTO payments (id, number, invoice_id, mode_id, amount, date, instrument_ref, comment, recorded_by)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
    )
    .bind(pay_id.to_string())
    .bind(&number)
    .bind(invoice_id.to_string())
    .bind(input.mode_id.to_string())
    .bind(input.amount.to_string())
    .bind(&input.date)
    .bind(&input.instrument_ref)
    .bind(&input.comment)
    .bind(auth.user.id.to_string())
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;

    // Recompute invoice payment status — was manual status juggling.
    let paid: Option<String> = sqlx::query_scalar(
        "SELECT CAST(COALESCE(SUM(amount),0) AS TEXT) FROM payments WHERE invoice_id=?1 AND voided_at IS NULL",
    )
    .bind(invoice_id.to_string())
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| bad())?;
    let due: Option<String> =
        sqlx::query_scalar("SELECT CAST(net_a_payer AS TEXT) FROM invoices WHERE id=?1")
            .bind(invoice_id.to_string())
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| bad())?;
    let paid = paid
        .and_then(|s| s.parse::<Decimal>().ok())
        .unwrap_or_default();
    let due = due
        .and_then(|s| s.parse::<Decimal>().ok())
        .unwrap_or_default();
    let status = if paid >= due {
        "paid"
    } else {
        "partially_paid"
    };
    sqlx::query("UPDATE invoices SET status=?1 WHERE id=?2 AND status != 'voided'")
        .bind(status)
        .bind(invoice_id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;

    tx.commit().await.map_err(|_| bad())?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "payment",
        Some(pay_id),
        serde_json::json!({"invoice_id": invoice_id, "amount": input.amount.to_string()}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": pay_id, "number": number})))
}

pub async fn list_payments(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(invoice_id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Payments, Permission::Read)?;
    let rows = sqlx::query(
        "SELECT id, number, mode_id, CAST(amount AS TEXT) AS amount, date, instrument_ref, comment
         FROM payments WHERE invoice_id = ?1 AND voided_at IS NULL ORDER BY date",
    )
    .bind(invoice_id.to_string())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    let items: Vec<serde_json::Value> = rows.iter().map(to_json).collect();
    Ok(Json(serde_json::json!({"payments": items})))
}

// ---------- credit note (avoir) ----------

/// Create a credit note against an invoice — the legacy `Avoir` doc merged into
/// the invoice model (is_credit_note + credit_note_of). Copies lines and
/// posts `return` stock movements (replaces manual reversal journal entries).
pub async fn credit_note(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Sales, Permission::Create)?;
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let mut tx = state.pool.begin().await.map_err(|_| bad())?;

    let src = sqlx::query(
        "SELECT client_id, agent_id, status, is_credit_note, aib_applies FROM invoices WHERE id = ?1",
    )
    .bind(id.to_string())
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| bad())?
    .ok_or(ApiError(StatusCode::NOT_FOUND, "invoice not found"))?;
    if src.get::<i64, _>("is_credit_note") == 1 {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "cannot credit a credit note",
        ));
    }
    if src.get::<&str, _>("status") == "voided" {
        return Err(ApiError(StatusCode::CONFLICT, "voided invoice"));
    }

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let seq = next_number(&mut tx, "invoice", "AV", &today[..4]).await?;
    let number = format!("AV{:08}", seq); // avoir prefix — evidence: ETAT_Facture_Normalisee_Avoir*

    let av_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO invoices (id, number, type_id, client_id, agent_id, date, status,
            is_credit_note, credit_note_of, aib_applies,
            total_ht, total_vat, total_ttc, aib, net_a_payer, created_by)
         SELECT ?1, ?2, type_id, client_id, agent_id, ?3, 'confirmed',
                1, ?4, aib_applies,
                -total_ht, -total_vat, -total_ttc, -aib, -net_a_payer, ?5
         FROM invoices WHERE id = ?4",
    )
    .bind(av_id.to_string())
    .bind(&number)
    .bind(&today)
    .bind(id.to_string())
    .bind(auth.user.id.to_string())
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;

    let lines = sqlx::query(
        "SELECT product_id, label, CAST(quantity AS TEXT) AS quantity,
                CAST(unit_price AS TEXT) AS unit_price, CAST(discount AS TEXT) AS discount,
                tax_group, sort
         FROM invoice_lines WHERE invoice_id = ?1 ORDER BY sort",
    )
    .bind(id.to_string())
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| bad())?;
    for (i, l) in lines.iter().enumerate() {
        sqlx::query(
            "INSERT INTO invoice_lines (id, invoice_id, product_id, label, quantity,
                unit_price, discount, tax_group, sort)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(av_id.to_string())
        .bind(l.get::<Option<&str>, _>("product_id"))
        .bind(l.get::<&str, _>("label"))
        .bind(l.get::<&str, _>("quantity"))
        .bind(l.get::<&str, _>("unit_price"))
        .bind(l.get::<&str, _>("discount"))
        .bind(l.get::<&str, _>("tax_group"))
        .bind(i as i64)
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;

        // Return goods to stock — replaces the legacy annulation journal fan-out.
        if let Some(pid) = l.get::<Option<&str>, _>("product_id") {
            let qty: Decimal = l.get::<&str, _>("quantity").parse().unwrap_or_default();
            sqlx::query(
                "INSERT INTO stock_movements (id, product_id, kind, quantity, document_type, document_id, recorded_by)
                 VALUES (?1, ?2, 'return', ?3, 'credit_note', ?4, ?5)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(pid)
            .bind(qty.to_string())
            .bind(av_id.to_string())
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
        }
    }

    tx.commit().await.map_err(|_| bad())?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "invoice",
        Some(av_id),
        serde_json::json!({"number": number, "credit_of": id}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": av_id, "number": number})))
}

// ---------- payment schedules (échéancier) ----------

#[derive(Deserialize)]
pub struct ScheduleInput {
    interest_rate: Option<Decimal>,
    installments: Vec<InstallmentInput>,
}

#[derive(Deserialize)]
pub struct InstallmentInput {
    due_date: String,
    amount: Decimal,
    notes: Option<String>,
}

/// Attach an installment plan — ECHEANCIER + DETAILSECHEANCIER + ECHEANCE.
pub async fn add_schedule(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(invoice_id): Path<Uuid>,
    Json(input): Json<ScheduleInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Payments, Permission::Create)?;
    if input.installments.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "schedule needs installments",
        ));
    }
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let mut tx = state.pool.begin().await.map_err(|_| bad())?;

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let total: Decimal = input.installments.iter().map(|i| i.amount).sum();
    let sched_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO payment_schedules (id, invoice_id, date, total, interest_rate)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )
    .bind(sched_id.to_string())
    .bind(invoice_id.to_string())
    .bind(&today)
    .bind(total.to_string())
    .bind(input.interest_rate.unwrap_or_default().to_string())
    .execute(&mut *tx)
    .await
    .map_err(|_| bad())?;

    for (i, inst) in input.installments.iter().enumerate() {
        sqlx::query(
            "INSERT INTO installments (id, schedule_id, number, due_date, amount, notes)
             VALUES (?1,?2,?3,?4,?5,?6)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(sched_id.to_string())
        .bind((i + 1) as i64)
        .bind(&inst.due_date)
        .bind(inst.amount.to_string())
        .bind(&inst.notes)
        .execute(&mut *tx)
        .await
        .map_err(|_| bad())?;
    }
    tx.commit().await.map_err(|_| bad())?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "payment_schedule",
        Some(sched_id),
        serde_json::json!({"invoice_id": invoice_id}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": sched_id})))
}

/// Due installments — REQ_Imprime_Echeances_dues_Par_Client / _Par_Periode.
pub async fn due_installments(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Payments, Permission::Read)?;
    let rows = sqlx::query(
        "SELECT i.id, i.due_date, CAST(i.amount AS TEXT) AS amount, i.number,
                s.invoice_id, inv.number AS invoice_number, inv.client_id, c.name AS client_name
         FROM installments i
         JOIN payment_schedules s ON s.id = i.schedule_id
         JOIN invoices inv ON inv.id = s.invoice_id
         JOIN clients c ON c.id = inv.client_id
         WHERE i.paid_at IS NULL AND i.due_date <= date('now')
         ORDER BY i.due_date",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    let items: Vec<serde_json::Value> = rows.iter().map(to_json).collect();
    Ok(Json(serde_json::json!({"installments": items})))
}
