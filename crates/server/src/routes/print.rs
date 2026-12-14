//! Printable HTML documents — the app saves this HTML to a temp file and
//! opens it in the browser, where `window.print()` pops the print dialog.
//! Covers facture, devis, commande, bon de livraison et bon de commande.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Html;
use best_domain::{Module, Permission};
use rust_decimal::Decimal;
use sqlx::{Row, SqlitePool};
use uuid::Uuid;

use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

fn bad() -> ApiError {
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error")
}
fn not_found() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "document not found")
}

fn dec(v: Option<&str>) -> Decimal {
    v.and_then(|s| s.parse().ok()).unwrap_or_default()
}

/// "270000" → "270 000"
fn money(d: Decimal) -> String {
    let n = d.round().to_string();
    let neg = n.starts_with('-');
    let digits: &str = n.trim_start_matches('-');
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(ch);
    }
    if neg {
        format!("-{out}")
    } else {
        out
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn opt(row: &sqlx::sqlite::SqliteRow, col: &str) -> String {
    if let Ok(Some(s)) = row.try_get::<Option<String>, _>(col) {
        return s;
    }
    // NUMERIC columns decode as f64 — money columns are stored that way.
    if let Ok(Some(f)) = row.try_get::<Option<f64>, _>(col) {
        return Decimal::try_from(f)
            .map(|d| d.to_string())
            .unwrap_or_default();
    }
    if let Ok(Some(i)) = row.try_get::<Option<i64>, _>(col) {
        return i.to_string();
    }
    String::new()
}

fn strcol(row: &sqlx::sqlite::SqliteRow, col: &str) -> String {
    row.try_get::<String, _>(col).unwrap_or_default()
}

struct DocData {
    title: &'static str,
    number: String,
    date: String,
    status: String,
    tiers_label: &'static str,
    tiers: String,
    tiers_ifu: String,
    lines: Vec<LineData>,
    priced: bool,                        // delivery notes carry no prices
    totals: Vec<(String, String, bool)>, // (label, value, grand)
}

struct LineData {
    article: String,
    qty: String,
    unit: String,
    discount: String,
    tax: String,
    total: String,
}

fn status_label(st: &str) -> &'static str {
    match st {
        "draft" => "Brouillon",
        "confirmed" => "Confirmée",
        "normalized" => "Certifiée",
        "voided" | "cancelled" => "Annulée",
        "open" => "Ouverte",
        "delivered" => "Livrée",
        "invoiced" => "Facturée",
        "received" => "Réceptionnée",
        _ => "",
    }
}

async fn load(pool: &SqlitePool, kind: &str, id: Uuid) -> Result<DocData, ApiError> {
    let id = id.to_string();
    match kind {
        "invoices" | "quotes" | "orders" | "delivery-notes" | "purchase-orders" => {}
        _ => return Err(not_found()),
    }
    let (doc_sql, lines_sql, title, tiers_label) = match kind {
        "invoices" => (
            "SELECT i.*, c.name AS tiers, c.ifu AS tiers_ifu FROM invoices i
             LEFT JOIN clients c ON c.id = i.client_id WHERE i.id = ?1",
            "SELECT label, reference, CAST(quantity AS TEXT) AS quantity,
                    CAST(unit_price AS TEXT) AS unit_price, CAST(discount AS TEXT) AS discount,
                    tax_group
             FROM invoice_lines WHERE invoice_id = ?1 ORDER BY sort",
            "FACTURE",
            "Client",
        ),
        "quotes" => (
            "SELECT q.*, c.name AS tiers, c.ifu AS tiers_ifu FROM quotes q
             LEFT JOIN clients c ON c.id = q.client_id WHERE q.id = ?1",
            "SELECT label, CAST(quantity AS TEXT) AS quantity,
                    CAST(unit_price AS TEXT) AS unit_price, CAST(discount AS TEXT) AS discount,
                    '' AS tax_group, NULL AS reference
             FROM quote_lines WHERE quote_id = ?1",
            "DEVIS",
            "Client",
        ),
        "orders" => (
            "SELECT o.*, c.name AS tiers, c.ifu AS tiers_ifu FROM orders o
             LEFT JOIN clients c ON c.id = o.client_id WHERE o.id = ?1",
            "SELECT label, reference, CAST(quantity AS TEXT) AS quantity,
                    CAST(unit_price AS TEXT) AS unit_price, CAST(discount AS TEXT) AS discount,
                    tax_group
             FROM order_lines WHERE order_id = ?1 ORDER BY sort",
            "COMMANDE",
            "Client",
        ),
        "delivery-notes" => (
            "SELECT d.*, c.name AS tiers, c.ifu AS tiers_ifu FROM delivery_notes d
             LEFT JOIN clients c ON c.id = d.client_id WHERE d.id = ?1",
            "SELECT label, CAST(quantity AS TEXT) AS quantity, NULL AS unit_price,
                    NULL AS discount, '' AS tax_group, NULL AS reference
             FROM delivery_note_lines WHERE note_id = ?1 ORDER BY sort",
            "BON DE LIVRAISON",
            "Client",
        ),
        _ => (
            "SELECT po.*, s.name AS tiers, s.ifu AS tiers_ifu FROM purchase_orders po
             LEFT JOIN suppliers s ON s.id = po.supplier_id WHERE po.id = ?1",
            "SELECT label, CAST(quantity AS TEXT) AS quantity,
                    CAST(unit_cost AS TEXT) AS unit_price, '0' AS discount,
                    '' AS tax_group, NULL AS reference
             FROM purchase_order_lines WHERE po_id = ?1 ORDER BY sort",
            "BON DE COMMANDE",
            "Fournisseur",
        ),
    };
    let doc = sqlx::query(doc_sql)
        .bind(&id)
        .fetch_optional(pool)
        .await
        .map_err(|_| bad())?
        .ok_or_else(not_found)?;
    let rows = sqlx::query(lines_sql)
        .bind(&id)
        .fetch_all(pool)
        .await
        .map_err(|_| bad())?;
    let priced = kind != "delivery-notes";
    let lines: Vec<LineData> = rows
        .iter()
        .map(|l| {
            let qty = dec(l.try_get::<&str, _>("quantity").ok());
            let price = dec(l.try_get::<&str, _>("unit_price").ok());
            let disc = dec(l.try_get::<&str, _>("discount").ok());
            let total = qty * price * (Decimal::ONE - disc);
            let reference = l
                .try_get::<&str, _>("reference")
                .ok()
                .unwrap_or_default()
                .to_string();
            let label = strcol(l, "label");
            let article = if reference.is_empty() {
                label
            } else {
                format!("{reference} — {label}")
            };
            let tax = match l.try_get::<&str, _>("tax_group").unwrap_or_default() {
                "A" => "Exonéré",
                "B" => "TVA 18 %",
                "C" => "Exportation",
                "D" => "Conventionnel",
                "E" => "Régime TPS",
                "F" => "Réservé",
                _ => "",
            }
            .to_string();
            LineData {
                article,
                qty: money(qty),
                unit: if priced { money(price) } else { String::new() },
                discount: if disc.is_zero() {
                    "—".into()
                } else {
                    format!("{} %", disc * Decimal::from(100))
                },
                tax,
                total: if priced { money(total) } else { String::new() },
            }
        })
        .collect();

    // Totals — stored on invoices; computed elsewhere.
    let mut totals: Vec<(String, String, bool)> = Vec::new();
    if priced {
        let ht: Decimal = rows
            .iter()
            .map(|l| {
                let q = dec(l.try_get::<&str, _>("quantity").ok());
                let p = dec(l.try_get::<&str, _>("unit_price").ok());
                let d = dec(l.try_get::<&str, _>("discount").ok());
                q * p * (Decimal::ONE - d)
            })
            .sum();
        if kind == "invoices" {
            let vat = dec(Some(opt(&doc, "total_vat").as_str()));
            let ttc = dec(Some(opt(&doc, "total_ttc").as_str()));
            let aib = dec(Some(opt(&doc, "aib").as_str()));
            let net = dec(Some(opt(&doc, "net_a_payer").as_str()));
            totals.push(("Total HT".into(), money(ht), false));
            if !vat.is_zero() {
                totals.push(("TVA".into(), money(vat), false));
            }
            if !aib.is_zero() {
                totals.push(("AIB".into(), money(aib), false));
            }
            totals.push(("Total TTC".into(), money(ttc), false));
            totals.push(("NET À PAYER".into(), money(net), true));
        } else {
            totals.push(("TOTAL".into(), money(ht), true));
        }
    }

    Ok(DocData {
        title,
        number: strcol(&doc, "number"),
        date: strcol(&doc, "date"),
        status: status_label(&strcol(&doc, "status")).to_string(),
        tiers_label,
        tiers: opt(&doc, "tiers"),
        tiers_ifu: opt(&doc, "tiers_ifu"),
        lines,
        priced,
        totals,
    })
}

async fn fiscal_block(pool: &SqlitePool, kind: &str, id: Uuid) -> String {
    if kind != "invoices" {
        return String::new();
    }
    let row = sqlx::query(
        "SELECT nim, counters, certificate_ref, qr_code FROM fiscal_certifications
         WHERE invoice_id = ?1 AND status = 'done'
         ORDER BY responded_at DESC LIMIT 1",
    )
    .bind(id.to_string())
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    let Some(r) = row else { return String::new() };
    let nim = opt(&r, "nim");
    let cert = opt(&r, "certificate_ref");
    let counters = opt(&r, "counters");
    let qr = opt(&r, "qr_code");
    // The DGI's `qrCode` is the signed payload (F;NIM;CODE;IFU;DATETIME) —
    // it must be rendered as an actual QR image on the printed invoice.
    let qr_html = if qr.is_empty() {
        String::new()
    } else if qr.len() > 60
        && qr
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c))
    {
        // Defensive: a base64-encoded image came through instead of a payload.
        format!(
            r#"<img src="data:image/png;base64,{qr}" style="width:110px;height:110px" alt="QR MECeF"/>"#
        )
    } else {
        match qrcode::QrCode::new(qr.as_bytes()) {
            Ok(code) => format!(
                r#"<div style="width:110px;height:110px">{}</div>"#,
                code.render::<qrcode::render::svg::Color>()
                    .min_dimensions(110, 110)
                    .build()
            ),
            Err(_) => format!("<div><b>QR :</b> {}</div>", esc(&qr)),
        }
    };
    format!(
        r#"<div class="fiscal"><div><b>Facture normalisée — éléments de sécurité MECeF / DGI</b><br/>
        NIM : {nim} &nbsp;·&nbsp; Compteurs : {counters} &nbsp;·&nbsp; Code : {cert}</div>{qr_html}</div>"#
    )
}

fn render(d: &DocData, company: &sqlx::sqlite::SqliteRow, fiscal: &str) -> String {
    let company_name = strcol(company, "name");
    let mut comp_bits: Vec<String> = Vec::new();
    let ifu = opt(company, "ifu");
    let rccm = opt(company, "rccm");
    let addr = opt(company, "address");
    let city = opt(company, "city");
    let phone = opt(company, "phone");
    if !ifu.is_empty() {
        comp_bits.push(format!("IFU {ifu}"));
    }
    if !rccm.is_empty() {
        comp_bits.push(format!("RCCM {rccm}"));
    }
    let place = [addr, city]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    if !place.is_empty() {
        comp_bits.push(place);
    }
    if !phone.is_empty() {
        comp_bits.push(format!("Tél. {phone}"));
    }

    let mut rows_html = String::new();
    for l in &d.lines {
        let (unit, disc, tax, total) = if d.priced {
            (
                format!(r#"<td class="num">{}</td>"#, l.unit),
                format!(r#"<td class="num">{}</td>"#, l.discount),
                format!("<td>{}</td>", l.tax),
                format!(r#"<td class="num">{}</td>"#, l.total),
            )
        } else {
            (String::new(), String::new(), String::new(), String::new())
        };
        rows_html.push_str(&format!(
            "<tr><td>{}</td><td class=\"num\">{}</td>{unit}{disc}{tax}{total}</tr>",
            esc(&l.article),
            l.qty
        ));
    }
    let price_head = if d.priced {
        r#"<th class="num">Prix unitaire</th><th class="num">Remise</th><th>Taxe</th><th class="num">Total HT</th>"#
    } else {
        ""
    };
    let mut totals_html = String::new();
    for (label, value, grand) in &d.totals {
        totals_html.push_str(&format!(
            r#"<tr{}><td>{label}</td><td class="num">{value} FCFA</td></tr>"#,
            if *grand { r#" class="grand""# } else { "" }
        ));
    }
    let tiers_line = if d.tiers_ifu.is_empty() {
        esc(&d.tiers)
    } else {
        format!("{} — IFU {}", esc(&d.tiers), esc(&d.tiers_ifu))
    };

    format!(
        r#"<!DOCTYPE html><html lang="fr"><head><meta charset="utf-8">
<title>{} {}</title>
<style>
@page {{ size: A4; margin: 16mm }}
body {{ font-family: "Segoe UI", Arial, sans-serif; color: #111; max-width: 780px; margin: 0 auto; font-size: 13px }}
.hdr {{ display: flex; justify-content: space-between; align-items: flex-start; margin-bottom: 22px }}
h1 {{ font-size: 20px; margin: 0 0 4px }}
.muted {{ color: #666; font-size: 12px }}
.tiers {{ margin: 10px 0 14px; font-size: 14px }}
table {{ width: 100%; border-collapse: collapse }}
th {{ background: #f1f5f9; text-align: left; padding: 7px 8px; border-bottom: 2px solid #cbd5e1; font-size: 12px }}
td {{ padding: 6px 8px; border-bottom: 1px solid #e5e7eb }}
.num {{ text-align: right }}
.totals {{ width: 300px; margin-left: auto; margin-top: 10px }}
.totals td {{ border: none; padding: 4px 8px }}
.totals tr.grand td {{ font-weight: 700; font-size: 15px; border-top: 2px solid #111 }}
.fiscal {{ margin-top: 26px; border-top: 3px solid #111; padding: 10px 2px; font-size: 12px; display: flex; justify-content: space-between; align-items: center; gap: 16px }}
.foot {{ margin-top: 30px; font-size: 11px; color: #94a3b8; text-align: center }}
</style>
<script>window.onload = function () {{ window.print(); }}</script>
</head><body>
<div class="hdr">
  <div><h1>{}</h1><div class="muted">{}</div></div>
  <div style="text-align:right"><h1>{}</h1><b>{}</b><br/><span class="muted">Date : {} — {}</span></div>
</div>
<div class="tiers"><b>{} :</b> {}</div>
<table><thead><tr><th>Article</th><th class="num">Qté</th>{}</tr></thead><tbody>{}</tbody></table>
{}
{}
<div class="foot">Document généré par StockFlow</div>
</body></html>"#,
        esc(&d.title.to_lowercase()),
        esc(&d.number),
        esc(&company_name),
        esc(&comp_bits.join(" · ")),
        d.title,
        esc(&d.number),
        esc(&d.date),
        esc(&d.status),
        d.tiers_label,
        tiers_line,
        price_head,
        rows_html,
        if totals_html.is_empty() {
            String::new()
        } else {
            format!(r#"<table class="totals">{totals_html}</table>"#)
        },
        fiscal,
    )
}

pub async fn doc(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path((kind, id)): Path<(String, Uuid)>,
) -> Result<Html<String>, ApiError> {
    let module = if kind == "purchase-orders" {
        Module::Purchasing
    } else {
        Module::Sales
    };
    auth.require(module, Permission::Read)?;
    let d = load(&state.pool, &kind, id).await?;
    let company = sqlx::query("SELECT * FROM company LIMIT 1")
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| bad())?
        .ok_or_else(bad)?;
    let fiscal = fiscal_block(&state.pool, &kind, id).await;
    Ok(Html(render(&d, &company, &fiscal)))
}
