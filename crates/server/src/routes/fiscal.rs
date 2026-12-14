//! e-MCeF transport — real DGI API per the OpenAPI spec (`/sygmef-emcf`).
//!
//! Two-phase certification: `POST /api/invoice` returns a pending `uid`
//! (+ tax breakdown), then `PUT /api/invoice/{uid}/confirm` returns the
//! security elements to print (qrCode, codeMECeFDGI, counters, nim).
//! `PUT .../cancel` reverses one. `GET /api/info/status` validates the token.
//!
//! Credentials live in `fiscal_settings` (write-only token over the API).

use std::sync::Arc;

use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::Json;
use best_domain::{AuditAction, Module, Permission};
use serde::Deserialize;
use sqlx::{Row, SqlitePool};
use uuid::Uuid;

use crate::audit;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

/// Base URLs — TEST lives on the developper portal, PROD on the api host.
/// The OpenAPI's relative `/sygmef-emcf` path hangs under each.
const DEFAULT_BASE: &str = "https://api.impots.bj/sygmef-emcf";
const TEST_BASE: &str = "https://developper.impots.bj/sygmef-emcf";

fn env_base(env: &str) -> &'static str {
    if env == "prod" {
        DEFAULT_BASE
    } else {
        TEST_BASE
    }
}

struct FiscalSettings {
    enabled: bool,
    auto_normalize: bool,
    environment: String, // dev | prod
    base_url: String,
    ifu: String,
    api_token: String, // resolved for `environment`
    dev_token: String,
    prod_token: String,
    declaration_sent: bool,
}

async fn load_settings(pool: &SqlitePool) -> Result<FiscalSettings, ApiError> {
    let row = sqlx::query(
        "SELECT enabled, auto_normalize, environment, endpoint_url, ifu, api_token,
                dev_token, prod_token, declaration_sent
         FROM fiscal_settings WHERE id = 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    let Some(r) = row else {
        return Ok(FiscalSettings {
            enabled: false,
            auto_normalize: false,
            environment: "dev".into(),
            base_url: TEST_BASE.into(),
            ifu: String::new(),
            api_token: String::new(),
            dev_token: String::new(),
            prod_token: String::new(),
            declaration_sent: false,
        });
    };
    let environment = r
        .get::<Option<&str>, _>("environment")
        .filter(|e| *e == "prod")
        .unwrap_or("dev")
        .to_string();
    let dev_token: String = r.get::<&str, _>("dev_token").to_string();
    let prod_token: String = r.get::<&str, _>("prod_token").to_string();
    // Resolve the token for the active environment, falling back to the
    // legacy single-token column written before v6.
    let legacy: String = r.get::<&str, _>("api_token").to_string();
    let api_token = if environment == "prod" {
        prod_token.clone()
    } else {
        dev_token.clone()
    };
    let api_token = if api_token.is_empty() {
        legacy
    } else {
        api_token
    };
    Ok(FiscalSettings {
        enabled: r.get::<i64, _>("enabled") != 0,
        auto_normalize: r.get::<i64, _>("auto_normalize") != 0,
        base_url: r
            .get::<Option<&str>, _>("endpoint_url")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| env_base(&environment))
            .trim_end_matches('/')
            .to_string(),
        environment,
        ifu: r
            .get::<Option<&str>, _>("ifu")
            .unwrap_or_default()
            .to_string(),
        api_token,
        dev_token,
        prod_token,
        declaration_sent: r.get::<i64, _>("declaration_sent") != 0,
    })
}

// ---------- settings endpoints ----------

/// Masked view — the tokens are write-only from the API's perspective.
/// Also reports the onboarding state: which environment is active, whether
/// the 20 mandatory test invoices all passed, whether the SFE declaration
/// dossier was sent, and whether a live (production) key is configured.
pub async fn get_settings(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Fiscal, Permission::Read)?;
    let s = load_settings(&state.pool).await?;
    let tail = |t: &str| -> String {
        t.chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect()
    };
    let (tests_total, tests_done): (i64, i64) =
        sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(status = 'done'), 0) FROM fiscal_test_runs")
            .fetch_one(&state.pool)
            .await
            .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(serde_json::json!({
        "enabled": s.enabled,
        "auto_normalize": s.auto_normalize,
        "environment": s.environment,
        "endpoint_url": s.base_url,
        "test_endpoint_url": TEST_BASE,
        "prod_endpoint_url": DEFAULT_BASE,
        "ifu": s.ifu,
        "has_token": !s.api_token.is_empty(),
        "token_tail": if s.api_token.is_empty() { String::new() } else { tail(&s.api_token) },
        "has_dev_token": !s.dev_token.is_empty(),
        "has_prod_token": !s.prod_token.is_empty(),
        "tests_total": tests_total,
        "tests_done": tests_done,
        "declaration_ready": tests_done >= 20,
        "declaration_sent": s.declaration_sent,
        "live": s.environment == "prod" && !s.prod_token.is_empty(),
    })))
}

#[derive(Deserialize)]
pub struct SettingsInput {
    enabled: Option<bool>,
    auto_normalize: Option<bool>,
    environment: Option<String>, // 'dev' | 'prod'
    endpoint_url: Option<String>,
    ifu: Option<String>,
    api_token: Option<String>, // token for `environment`; None/"" = keep existing
    declaration_sent: Option<bool>,
}

/// Self-service registration — the company writes its own IFU + a token per
/// environment (dev portal key first, production key once the declaration is
/// accepted by the DGI). The app ships free; certification is configuration.
pub async fn put_settings(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<SettingsInput>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Fiscal, Permission::Admin)?;
    let cur = load_settings(&state.pool).await?;
    let environment = input
        .environment
        .filter(|e| e == "dev" || e == "prod")
        .unwrap_or(cur.environment);
    // A pasted token goes to the slot of the environment being saved.
    let (dev_token, prod_token) = match input.api_token.filter(|t| !t.is_empty()) {
        Some(t) if environment == "prod" => (cur.dev_token, t),
        Some(t) => (t, cur.prod_token),
        None => (cur.dev_token, cur.prod_token),
    };
    let resolved = if environment == "prod" {
        prod_token.clone()
    } else {
        dev_token.clone()
    };
    let endpoint_url = input
        .endpoint_url
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| env_base(&environment).into());
    sqlx::query(
        "INSERT INTO fiscal_settings
            (id, enabled, auto_normalize, environment, endpoint_url, ifu,
             api_token, dev_token, prod_token, declaration_sent)
         VALUES (1, COALESCE(?1,0), COALESCE(?2,0), ?4, ?3, COALESCE(?5,''),
                 ?6, ?7, ?8, COALESCE(?9,0))
         ON CONFLICT (id) DO UPDATE SET
            enabled = COALESCE(?1, enabled),
            auto_normalize = COALESCE(?2, auto_normalize),
            endpoint_url = ?3,
            environment = ?4,
            ifu = COALESCE(?5, ifu),
            api_token = ?6,
            dev_token = ?7,
            prod_token = ?8,
            declaration_sent = COALESCE(?9, declaration_sent)",
    )
    .bind(input.enabled.map(|b| b as i64))
    .bind(input.auto_normalize.map(|b| b as i64))
    .bind(endpoint_url.trim_end_matches('/'))
    .bind(&environment)
    .bind(input.ifu)
    .bind(&resolved)
    .bind(&dev_token)
    .bind(&prod_token)
    .bind(input.declaration_sent.map(|b| b as i64))
    .execute(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Update,
        "fiscal_settings",
        None,
        serde_json::json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- payload building (InvoiceRequestDataDto) ----------

/// Build the e-MCeF request for one of our invoices.
/// `price` is an int64 unit price TTC (FCFA has no cents — round half up);
/// `aib` enum A = 1% (retenue IFU'd client), B = 5%; absent = not applicable.
async fn build_payload(
    pool: &SqlitePool,
    invoice_id: Uuid,
    operator_name: &str,
    operator_id: &str,
) -> Result<serde_json::Value, ApiError> {
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let inv = sqlx::query(
        "SELECT i.number, i.is_credit_note, i.aib_applies,
                CAST(i.total_ttc AS TEXT) AS total_ttc,
                c.name AS client_name, c.ifu AS client_ifu, c.phone AS client_phone,
                (SELECT fc.certificate_ref FROM fiscal_certifications fc
                  WHERE fc.invoice_id = i.credit_note_of AND fc.status = 'done'
                    AND fc.certificate_ref IS NOT NULL
                  ORDER BY fc.responded_at DESC LIMIT 1) AS credit_ref
         FROM invoices i JOIN clients c ON c.id = i.client_id WHERE i.id = ?1",
    )
    .bind(invoice_id.to_string())
    .fetch_one(pool)
    .await
    .map_err(|_| bad())?;

    let lines = sqlx::query(
        "SELECT l.label, l.tax_group,
                CAST(l.quantity AS TEXT) AS quantity,
                CAST(l.unit_price AS TEXT) AS unit_price,
                CAST(l.discount AS TEXT) AS discount,
                CAST(l.unit_price * (1 - l.discount) * (1 + CASE l.tax_group WHEN 'B' THEN 0.18 ELSE 0 END) AS TEXT) AS price_ttc,
                p.reference AS product_code
         FROM invoice_lines l LEFT JOIN products p ON p.id = l.product_id
         WHERE l.invoice_id = ?1 ORDER BY l.sort",
    )
    .bind(invoice_id.to_string())
    .fetch_all(pool)
    .await
    .map_err(|_| bad())?;

    let items: Vec<_> = lines
        .iter()
        .map(|l| {
            let price: f64 = l.get::<&str, _>("price_ttc").parse().unwrap_or_default();
            serde_json::json!({
                "code": l.get::<Option<&str>, _>("product_code"),
                "name": l.get::<&str, _>("label"),
                "price": price.round() as i64,
                "quantity": l.get::<&str, _>("quantity").parse::<f64>().unwrap_or_default(),
                "taxGroup": l.get::<&str, _>("tax_group"),
            })
        })
        .collect();

    let is_credit = inv.get::<i64, _>("is_credit_note") != 0;
    let total: f64 = inv.get::<&str, _>("total_ttc").parse().unwrap_or_default();
    let mut payload = serde_json::json!({
        "ifu": sqlx::query_scalar::<_, Option<String>>("SELECT ifu FROM fiscal_settings WHERE id=1")
            .fetch_optional(pool).await.ok().flatten().unwrap_or_default(),
        "type": if is_credit { "FA" } else { "FV" },
        "items": items,
        "client": {
            "ifu": inv.get::<Option<&str>, _>("client_ifu"),
            "name": inv.get::<&str, _>("client_name"),
            "contact": inv.get::<Option<&str>, _>("client_phone"),
        },
        "operator": { "id": operator_id, "name": operator_name },
        "payment": [{ "name": "ESPECES", "amount": total.abs().round() as i64 }],
    });
    if inv.get::<i64, _>("aib_applies") != 0 {
        payload["aib"] = serde_json::json!("A"); // 1% — aibA group
    }
    if is_credit {
        // FA/EA: the DGI requires the original invoice's 24-char MECeF code
        // — which only exists once that invoice is certified.
        let Some(r) = inv.get::<Option<&str>, _>("credit_ref") else {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "La facture d'origine n'est pas encore certifiée — certifiez-la d'abord.",
            ));
        };
        payload["reference"] = serde_json::json!(r);
    }
    Ok(payload)
}

// ---------- certification ----------

struct Http {
    client: reqwest::Client,
    base: String,
    token: String,
}

/// Read a response as JSON, keeping status + raw body in the error so a
/// failure is diagnosable instead of a bare "null".
async fn read_json(r: reqwest::Response) -> Result<serde_json::Value, String> {
    let status = r.status();
    let text = r
        .text()
        .await
        .map_err(|e| format!("lecture réponse : {e}"))?;
    serde_json::from_str(&text).map_err(|_| {
        format!(
            "HTTP {status} — réponse non-JSON : {}",
            &text[..text.len().min(300)]
        )
    })
}

impl Http {
    async fn post_invoice(&self, payload: &serde_json::Value) -> Result<serde_json::Value, String> {
        for attempt in 0..2 {
            let sent = self
                .client
                .post(format!("{}/api/invoice", self.base))
                .bearer_auth(&self.token)
                .json(payload)
                .send()
                .await;
            match sent {
                Err(e) if attempt == 0 && e.is_connect() => {
                    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                    continue;
                }
                Err(e) => return Err(format!("envoi requête : {e}")),
                Ok(r) => return read_json(r).await,
            }
        }
        unreachable!()
    }

    async fn put(&self, uid: &str, op: &str) -> Result<serde_json::Value, String> {
        // Retry once on transport failure — local DNS drops are transient and
        // a pending uid must reach confirm/cancel or the invoice is lost.
        for attempt in 0..2 {
            let sent = self
                .client
                .put(format!("{}/api/invoice/{uid}/{op}", self.base))
                .bearer_auth(&self.token)
                // IIS in front of the DGI API demands Content-Length even on
                // empty confirms — an empty .body() alone doesn't emit it.
                .header(reqwest::header::CONTENT_LENGTH, "0")
                .body("")
                .send()
                .await;
            match sent {
                Err(e) if attempt == 0 && e.is_connect() => {
                    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                    continue;
                }
                Err(e) => return Err(format!("envoi requête : {e}")),
                Ok(r) => return read_json(r).await,
            }
        }
        unreachable!()
    }

    async fn get(&self, path: &str) -> Result<serde_json::Value, String> {
        for attempt in 0..2 {
            let sent = self
                .client
                .get(format!("{}{path}", self.base))
                .bearer_auth(&self.token)
                .send()
                .await;
            match sent {
                Err(e) if attempt == 0 && e.is_connect() => {
                    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                    continue;
                }
                Err(e) => return Err(format!("envoi requête : {e}")),
                Ok(r) => return read_json(r).await,
            }
        }
        unreachable!()
    }
}

/// Certify one invoice: journal request → POST → PUT confirm → journal
/// security elements. Mirrors WDMECeF's request/response journal.
pub async fn certify(
    pool: &SqlitePool,
    invoice_id: Uuid,
    operator_name: &str,
    operator_id: &str,
) -> Result<serde_json::Value, ApiError> {
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let settings = load_settings(pool).await?;
    let payload = build_payload(pool, invoice_id, operator_name, operator_id).await?;

    let cert_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO fiscal_certifications (id, invoice_id, requested_at, request_payload, status)
         VALUES (?1, ?2, datetime('now'), ?3, 'pending')",
    )
    .bind(cert_id.to_string())
    .bind(invoice_id.to_string())
    .bind(payload.to_string())
    .execute(pool)
    .await
    .map_err(|_| bad())?;

    if !settings.enabled || settings.api_token.is_empty() {
        sqlx::query("UPDATE fiscal_certifications SET status='skipped' WHERE id=?1")
            .bind(cert_id.to_string())
            .execute(pool)
            .await
            .map_err(|_| bad())?;
        return Ok(serde_json::json!({"certification_id": cert_id, "status": "skipped"}));
    }

    let http = Http {
        client: reqwest::Client::new(),
        base: settings.base_url.clone(),
        token: settings.api_token.clone(),
    };

    // Phase 1 — submit, get the pending uid.
    let resp = http.post_invoice(&payload).await;
    let uid = resp
        .as_ref()
        .ok()
        .and_then(|v| v.get("uid").and_then(|u| u.as_str()).map(String::from));
    if let Some(uid) = &uid {
        sqlx::query("UPDATE fiscal_certifications SET emcf_uid=?1 WHERE id=?2")
            .bind(uid)
            .bind(cert_id.to_string())
            .execute(pool)
            .await
            .map_err(|_| bad())?;
    }
    let Some(uid) = uid else {
        // Keep the DGI's own answer (errorCode/errorDesc) — "no uid" alone
        // hides the real reason, e.g. a wrong reference format.
        let (body, err) = match resp {
            Ok(v) => {
                let desc = v
                    .get("errorDesc")
                    .and_then(|d| d.as_str())
                    .map(String::from)
                    .unwrap_or_else(|| "réponse sans uid".into());
                (v, desc)
            }
            Err(e) => (serde_json::json!({"error": e}), e),
        };
        sqlx::query(
            "UPDATE fiscal_certifications SET status='failed', responded_at=datetime('now'),
             response_payload=?1 WHERE id=?2",
        )
        .bind(body.to_string())
        .bind(cert_id.to_string())
        .execute(pool)
        .await
        .map_err(|_| bad())?;
        return Ok(
            serde_json::json!({"certification_id": cert_id, "status": "failed", "error": err}),
        );
    };

    // Phase 2 — confirm, get the security elements. Keep the real transport
    // error in the journal when it fails (it used to be swallowed as null).
    let sec_result = http.put(&uid, "confirm").await;
    let confirm_err = sec_result.as_ref().err().cloned();
    let sec = sec_result.unwrap_or(serde_json::Value::Null);
    let stored = if let Some(e) = &confirm_err {
        serde_json::json!({"confirm_error": e})
    } else {
        sec.clone()
    };
    let error_code = sec.get("errorCode").and_then(|v| v.as_str()).unwrap_or("");
    let ok = sec.get("qrCode").is_some() || error_code == "0" || error_code == "S0";
    let status = if ok { "done" } else { "failed" };
    let cert_ref = sec
        .get("codeMECeFDGI")
        .and_then(|v| v.as_str())
        .map(String::from);

    sqlx::query(
        "UPDATE fiscal_certifications SET status=?1, responded_at=datetime('now'),
            response_payload=?2, certificate_ref=?3, qr_code=?4, counters=?5, nim=?6
         WHERE id=?7",
    )
    .bind(status)
    .bind(stored.to_string())
    .bind(&cert_ref)
    .bind(sec.get("qrCode").and_then(|v| v.as_str()))
    .bind(sec.get("counters").and_then(|v| v.as_str()))
    .bind(sec.get("nim").and_then(|v| v.as_str()))
    .bind(cert_id.to_string())
    .execute(pool)
    .await
    .map_err(|_| bad())?;

    if ok {
        sqlx::query("UPDATE invoices SET status='normalized' WHERE id=?1")
            .bind(invoice_id.to_string())
            .execute(pool)
            .await
            .map_err(|_| bad())?;
    }
    Ok(serde_json::json!({
        "certification_id": cert_id, "status": status, "emcf_uid": uid,
        "certificate_ref": cert_ref, "response": sec,
    }))
}

/// Cancel a certification — PUT /api/invoice/{uid}/cancel on the latest
/// successful certification of the invoice (called when the invoice voids).
pub async fn cancel(pool: &SqlitePool, invoice_id: Uuid) -> Result<(), ApiError> {
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let settings = load_settings(pool).await?;
    if !settings.enabled || settings.api_token.is_empty() {
        return Ok(());
    }
    let uid: Option<String> = sqlx::query_scalar(
        "SELECT emcf_uid FROM fiscal_certifications
         WHERE invoice_id=?1 AND status='done' AND emcf_uid IS NOT NULL
         ORDER BY responded_at DESC LIMIT 1",
    )
    .bind(invoice_id.to_string())
    .fetch_optional(pool)
    .await
    .map_err(|_| bad())?;
    let Some(uid) = uid else { return Ok(()) };
    let http = Http {
        client: reqwest::Client::new(),
        base: settings.base_url,
        token: settings.api_token,
    };
    let _ = http.put(&uid, "cancel").await;
    sqlx::query(
        "UPDATE fiscal_certifications SET status='cancelled' WHERE invoice_id=?1 AND emcf_uid=?2",
    )
    .bind(invoice_id.to_string())
    .bind(&uid)
    .execute(pool)
    .await
    .map_err(|_| bad())?;
    Ok(())
}

// ---------- communication journal ----------

/// GET /fiscal/journal — every exchange with the DGI, newest first. Each row
/// carries the invoice number, the outcome, the MECeF elements when done,
/// and the extracted error (errorDesc / transport) when it failed.
pub async fn journal(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Fiscal, Permission::Read)?;
    let rows = sqlx::query(
        "SELECT fc.requested_at, fc.status, fc.emcf_uid, fc.certificate_ref,
                fc.nim, fc.counters, fc.response_payload, fc.request_payload,
                i.number AS invoice_number
         FROM fiscal_certifications fc
         LEFT JOIN invoices i ON i.id = fc.invoice_id
         ORDER BY fc.requested_at DESC LIMIT 100",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    let items: Vec<_> = rows
        .iter()
        .map(|r| {
            let resp = r
                .get::<Option<&str>, _>("response_payload")
                .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok());
            let error = resp
                .as_ref()
                .and_then(|v| {
                    v.get("errorDesc")
                        .or_else(|| v.get("confirm_error"))
                        .or_else(|| v.get("error"))
                        .and_then(|d| d.as_str())
                })
                .map(String::from);
            serde_json::json!({
                "at": r.get::<&str, _>("requested_at"),
                "invoice": r.get::<Option<&str>, _>("invoice_number"),
                "status": r.get::<&str, _>("status"),
                "emcf_uid": r.get::<Option<&str>, _>("emcf_uid"),
                "certificate_ref": r.get::<Option<&str>, _>("certificate_ref"),
                "nim": r.get::<Option<&str>, _>("nim"),
                "counters": r.get::<Option<&str>, _>("counters"),
                "error": error,
            })
        })
        .collect();
    Ok(Json(serde_json::json!({"journal": items})))
}

// ---------- status probe (replaces a junk test invoice) ----------

/// GET /fiscal/status → proxies GET /api/info/status: validates the token and
/// returns ifu/nim/tokenValid/serverDateTime + pending request count.
pub async fn status(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Fiscal, Permission::Read)?;
    let s = load_settings(&state.pool).await?;
    if s.api_token.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, "no api_token configured"));
    }
    let http = Http {
        client: reqwest::Client::new(),
        base: s.base_url,
        token: s.api_token,
    };
    match http.get("/api/info/status").await {
        Ok(v) => Ok(Json(v)),
        Err(_e) => Err(ApiError(
            StatusCode::BAD_GATEWAY,
            "fiscal endpoint unreachable",
        )),
    }
}

// ---------- auto-declaration (SFE self-declaration to DGI) ----------

/// The 20 mandatory test cases from annexe 2 of the declaration form.
/// Each entry: (invoice_type, items [(label, tax_group, qty, tax_specific)], aib, client)
type TestItem = (&'static str, &'static str, f64, i64);
type TestCase = (i64, &'static str, Vec<TestItem>, Option<&'static str>, bool);

fn test_cases() -> Vec<TestCase> {
    const A: &str = "A";
    const B: &str = "B";
    const C: &str = "C";
    const D: &str = "D";
    const E: &str = "E";
    vec![
        (1, "FV", vec![("Article exonéré", A, 1.0, 0)], None, false),
        (2, "FV", vec![("Article taxable", B, 1.0, 0)], None, false),
        (
            3,
            "FV",
            vec![
                ("Article exonéré", A, 2.0, 0),
                ("Article taxable", B, 3.0, 0),
            ],
            None,
            false,
        ),
        (
            4,
            "FV",
            vec![
                ("Article exonéré", A, 2.5, 0),
                ("Article taxable", B, 3.25, 0),
            ],
            None,
            false,
        ),
        (
            5,
            "FV",
            vec![
                ("Article exonéré", A, 2.0, 0),
                ("Article taxable", B, 3.0, 0),
            ],
            None,
            true,
        ),
        (
            6,
            "FA",
            vec![
                ("Article exonéré", A, 2.0, 0),
                ("Article taxable", B, 3.0, 0),
            ],
            None,
            true,
        ),
        (7, "FV", vec![("Article taxable", B, 3.0, 100)], None, true),
        (
            8,
            "FV",
            vec![
                ("Article exonéré", A, 2.0, 0),
                ("Article taxable", B, 3.0, 0),
            ],
            Some("B"),
            false,
        ),
        (
            9,
            "FV",
            vec![
                ("Article exonéré", A, 2.0, 0),
                ("Article taxable", B, 3.0, 0),
            ],
            Some("A"),
            true,
        ),
        (
            10,
            "FV",
            vec![
                ("Article exonéré", A, 2.0, 0),
                ("Article taxable", B, 3.0, 100),
            ],
            Some("B"),
            false,
        ),
        (11, "FV", vec![("Article taxable", B, 2.0, 50)], None, true), // taxe de séjour via taxSpecific
        (
            12,
            "FV",
            vec![("Article régime d'exception", D, 2.0, 0)],
            None,
            false,
        ),
        (
            13,
            "FV",
            vec![("Article régime d'exception", D, 2.0, 100)],
            None,
            false,
        ),
        (
            14,
            "FV",
            vec![("Article régime fiscal TPS", E, 2.0, 0)],
            None,
            false,
        ),
        (
            15,
            "FV",
            vec![("Article régime fiscal TPS", E, 2.0, 100)],
            None,
            false,
        ),
        (
            16,
            "EV",
            vec![("Article exportation", C, 2.0, 0)],
            None,
            false,
        ),
        (
            17,
            "EV",
            vec![
                ("Article exonéré", A, 2.0, 0),
                ("Article exportation", C, 3.0, 0),
            ],
            None,
            false,
        ),
        (
            18,
            "EA",
            vec![("Article exportation", C, 2.0, 0)],
            None,
            false,
        ),
        (
            19,
            "EV",
            vec![("Article régime fiscal TPS", E, 2.0, 0)],
            None,
            false,
        ),
        (
            20,
            "EA",
            vec![("Article régime fiscal TPS", E, 2.0, 0)],
            None,
            false,
        ),
    ]
}

/// POST /fiscal/test-suite — runs all 20 declaration test invoices against the
/// configured (TEST) endpoint in a background task; poll GET /fiscal/test-suite.
pub async fn run_test_suite(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Fiscal, Permission::Validate)?;
    let settings = load_settings(&state.pool).await?;
    if settings.api_token.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, "no api_token configured"));
    }
    let pool = state.pool.clone();
    let login = auth.user.login.clone();
    let uid_str = auth.user.id.to_string();
    tokio::spawn(async move {
        let http = Http {
            client: reqwest::Client::new(),
            base: settings.base_url,
            token: settings.api_token,
        };
        sqlx::query("DELETE FROM fiscal_test_runs")
            .execute(&pool)
            .await
            .ok();
        // codeMECeFDGI of each confirmed test — credit notes (FA/EA) must
        // reference the code of the invoice they cancel.
        let mut codes: std::collections::HashMap<i64, String> = Default::default();
        for (n, typ, items, aib, client_named) in test_cases() {
            let total: i64 = items
                .iter()
                .map(|(_, g, q, ts)| {
                    let unit: f64 = if *g == "B" { 1180.0 } else { 1000.0 };
                    (unit * q + *ts as f64).round() as i64
                })
                .sum();
            let mut payload = serde_json::json!({
                "ifu": settings.ifu,
                "type": typ,
                "items": items.iter().map(|(name, g, q, ts)| serde_json::json!({
                    "name": name,
                    "price": (if *g == "B" { 1180.0_f64 } else { 1000.0 }) as i64,
                    "quantity": q,
                    "taxGroup": g,
                    "taxSpecific": if *ts > 0 { Some(*ts) } else { None },
                })).collect::<Vec<_>>(),
                "operator": {"id": uid_str, "name": login},
                "payment": [{"name": "ESPECES", "amount": total}],
            });
            if let Some(a) = aib {
                payload["aib"] = serde_json::json!(a);
            }
            if client_named {
                payload["client"] = serde_json::json!({
                    "ifu": settings.ifu, "name": "Client TEST SFE", "contact": "96000000",
                });
            }
            // Avoirs (FA/EA) reference the codeMECeFDGI of the invoice they
            // cancel — per the DGI test matrix: 6 cancels 5, 18 cancels 16,
            // 20 cancels 19.
            let ref_of = match n {
                6 => Some(5),
                18 => Some(16),
                20 => Some(19),
                _ => None,
            };

            let run_id = Uuid::new_v4();
            let mut first = match ref_of {
                Some(r) => match codes.get(&r) {
                    Some(code) => {
                        payload["reference"] = serde_json::json!(code);
                        http.post_invoice(&payload).await
                    }
                    None => Err(format!(
                        "test #{r} non certifié — impossible de référencer la facture d'origine"
                    )),
                },
                None => http.post_invoice(&payload).await,
            };
            // A freshly-confirmed source invoice takes a moment to be found
            // ("facture originale introuvable") — retry while it propagates.
            for _ in 0..3 {
                let missing_ref = matches!(
                    &first,
                    Ok(v) if v.get("errorCode").and_then(|c| c.as_str()) == Some("11")
                );
                if !missing_ref {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                first = http.post_invoice(&payload).await;
            }
            let uid = first
                .as_ref()
                .ok()
                .and_then(|v| v.get("uid").and_then(|u| u.as_str()).map(String::from));
            let (status, sec, err) = if let Some(uid) = uid {
                match http.put(&uid, "confirm").await {
                    Ok(s) => ("done", s, None),
                    Err(e) => {
                        // Free the pending slot — DGI caps unconfirmed
                        // invoices, so a failed confirm must not linger.
                        let _ = http.put(&uid, "cancel").await;
                        (
                            "failed",
                            serde_json::json!({"uid": uid, "confirm_error": &e}),
                            Some(e),
                        )
                    }
                }
            } else {
                match first {
                    // JSON answer without uid — keep the DGI error body.
                    Ok(v) => (
                        "failed",
                        v.clone(),
                        Some(
                            v.get("errorDesc")
                                .and_then(|d| d.as_str())
                                .map(String::from)
                                .unwrap_or_else(|| "no uid".into()),
                        ),
                    ),
                    Err(e) => ("failed", serde_json::Value::Null, Some(e)),
                }
            };
            if let Some(code) = sec.get("codeMECeFDGI").and_then(|v| v.as_str()) {
                codes.insert(n, code.to_string());
            }
            sqlx::query(
                "INSERT INTO fiscal_test_runs (id, test_number, invoice_type, request_payload,
                    response_payload, status, error_desc, code_mecef_dgi, qr_code)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            )
            .bind(run_id.to_string())
            .bind(n)
            .bind(typ)
            .bind(payload.to_string())
            .bind(sec.to_string())
            .bind(status)
            .bind(&err)
            .bind(sec.get("codeMECeFDGI").and_then(|v| v.as_str()))
            .bind(sec.get("qrCode").and_then(|v| v.as_str()))
            .execute(&pool)
            .await
            .ok();
        }
    });
    Ok(Json(serde_json::json!({"started": true, "tests": 20})))
}

/// GET /fiscal/test-suite — current test results.
pub async fn test_suite_status(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Fiscal, Permission::Read)?;
    let rows = sqlx::query(
        "SELECT test_number, invoice_type, status, error_desc, code_mecef_dgi
         FROM fiscal_test_runs ORDER BY test_number",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    let items: Vec<_> = rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "test_number": r.get::<i64, _>("test_number"),
                "invoice_type": r.get::<&str, _>("invoice_type"),
                "status": r.get::<&str, _>("status"),
                "error": r.get::<Option<&str>, _>("error_desc"),
                "code_mecef_dgi": r.get::<Option<&str>, _>("code_mecef_dgi"),
            })
        })
        .collect();
    Ok(Json(serde_json::json!({"tests": items})))
}

/// GET /fiscal/declaration — the auto-declaration form (annexe 1) pre-filled
/// from company + fiscal settings, plus annexe 2 test results. Printable HTML.
pub async fn declaration(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<([(header::HeaderName, String); 1], String), ApiError> {
    auth.require(Module::Fiscal, Permission::Read)?;
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");

    let c = sqlx::query("SELECT * FROM company LIMIT 1")
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| bad())?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "company not configured"))?;
    let s = load_settings(&state.pool).await?;
    let g = |k: &str| c.get::<Option<String>, _>(k).unwrap_or_default();

    let tests = sqlx::query(
        "SELECT test_number, invoice_type, status, code_mecef_dgi, qr_code,
                request_payload, response_payload
         FROM fiscal_test_runs ORDER BY test_number",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|_| bad())?;
    let mut rows = String::new();
    for t in &tests {
        rows.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            t.get::<i64, _>("test_number"),
            t.get::<&str, _>("invoice_type"),
            t.get::<&str, _>("status"),
            t.get::<Option<&str>, _>("code_mecef_dgi").unwrap_or("—"),
        ));
    }

    // Annexe 3 — one printable page per certified test invoice, QR visible.
    // These are the "captures d'écran des factures de test" the DGI asks for.
    let mut pages = String::new();
    for t in &tests {
        if t.get::<&str, _>("status") != "done" {
            continue;
        }
        let n = t.get::<i64, _>("test_number");
        let typ = t.get::<&str, _>("invoice_type");
        let typ_label = match typ {
            "FV" => "Facture de vente",
            "FA" => "Facture d'avoir",
            "EV" => "Facture de vente (exportation)",
            "EA" => "Facture d'avoir (exportation)",
            _ => typ,
        };
        let req: serde_json::Value = serde_json::from_str(
            t.get::<Option<&str>, _>("request_payload")
                .unwrap_or("null"),
        )
        .unwrap_or_default();
        let resp: serde_json::Value = serde_json::from_str(
            t.get::<Option<&str>, _>("response_payload")
                .unwrap_or("null"),
        )
        .unwrap_or_default();
        let client = req["client"]["name"]
            .as_str()
            .unwrap_or("Client de passage");
        let mut lines = String::new();
        for it in req["items"].as_array().cloned().unwrap_or_default() {
            let qty = it["quantity"].as_f64().unwrap_or(0.);
            let price = it["price"].as_f64().unwrap_or(0.);
            let ts = it["taxSpecific"].as_f64().unwrap_or(0.);
            lines.push_str(&format!(
                "<tr><td>{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td>{}</td><td class=\"num\">{}</td></tr>",
                esc_html(it["name"].as_str().unwrap_or("")),
                fmt_qty(qty),
                fmt_fcfa(price),
                it["taxGroup"].as_str().unwrap_or(""),
                fmt_fcfa(qty * price + ts),
            ));
        }
        let total = resp["total"].as_f64().unwrap_or(0.);
        let vat = resp["vab"].as_f64().unwrap_or(0.)
            + resp["vad"].as_f64().unwrap_or(0.)
            + resp["ts"].as_f64().unwrap_or(0.);
        let nim = resp["nim"].as_str().unwrap_or("");
        let counters = resp["counters"].as_str().unwrap_or("");
        let code = t.get::<Option<&str>, _>("code_mecef_dgi").unwrap_or("—");
        let qr_payload = t.get::<Option<&str>, _>("qr_code").unwrap_or_default();
        let qr_html = match qrcode::QrCode::new(qr_payload.as_bytes()) {
            Ok(q) => format!(
                r#"<div style="width:110px;height:110px">{}</div>"#,
                q.render::<qrcode::render::svg::Color>()
                    .min_dimensions(110, 110)
                    .build()
            ),
            Err(_) => String::new(),
        };
        pages.push_str(&format!(
            r#"<div class="tp">
<div class="tphead"><div><b>{cname}</b><br/>IFU {cifu}</div>
<div style="text-align:right"><b>{typ_label} — test n°{n}</b><br/>Client : {client}<br/>{dt}</div></div>
<table><tr><th>Article</th><th>Qté</th><th>Prix</th><th>Groupe</th><th>Total</th></tr>{lines}</table>
<p class="num"><b>TVA : {vat} F &nbsp;·&nbsp; Total TTC : {total} F</b></p>
<div class="fiscal"><div><b>Facture normalisée — éléments de sécurité MECeF / DGI</b><br/>
NIM : {nim} &nbsp;·&nbsp; Compteurs : {counters} &nbsp;·&nbsp; Code : {code}</div>{qr_html}</div>
</div>"#,
            cname = esc_html(&g("name")),
            cifu = s.ifu,
            n = n,
            typ_label = typ_label,
            client = esc_html(client),
            dt = esc_html(resp["dateTime"].as_str().unwrap_or("")),
            lines = lines,
            vat = fmt_fcfa(vat),
            total = fmt_fcfa(total),
            nim = esc_html(nim),
            counters = esc_html(counters),
            code = esc_html(code),
            qr_html = qr_html,
        ));
    }

    let html = format!(
        r#"<!doctype html><html lang="fr"><head><meta charset="utf-8">
<title>Auto-déclaration SFE — {name}</title>
<style>body{{font-family:system-ui;max-width:800px;margin:2rem auto}}
table{{border-collapse:collapse;width:100%}}td,th{{border:1px solid #999;padding:4px 8px;text-align:left}}
h1{{font-size:1.4rem}} h2{{font-size:1.1rem;margin-top:2rem}} .lbl{{color:#555;width:40%}}
.num{{text-align:right}} .tp{{border:1px solid #999;padding:18px;margin-top:1.5rem;page-break-before:always}}
.tphead{{display:flex;justify-content:space-between;margin-bottom:12px}}
.fiscal{{display:flex;justify-content:space-between;align-items:center;gap:1rem;border:2px solid #000;padding:10px;margin-top:12px}}
@media print{{.tp{{page-break-before:always}}}}</style>
</head><body>
<h1>Déclaration de conformité — Auto-déclaration de SFE (e-MECeF)</h1>
<h2>Informations sur le contribuable</h2>
<table>
<tr><td class="lbl">Nom commercial</td><td>{name}</td></tr>
<tr><td class="lbl">Régime fiscal</td><td>{regime}</td></tr>
<tr><td class="lbl">IFU</td><td>{ifu}</td></tr>
<tr><td class="lbl">RCCM</td><td>{rccm}</td></tr>
<tr><td class="lbl">Département</td><td>{dept}</td></tr>
<tr><td class="lbl">Ville / Commune</td><td>{city}</td></tr>
<tr><td class="lbl">Arrondissement</td><td>{arr}</td></tr>
<tr><td class="lbl">QIP</td><td>{qip}</td></tr>
<tr><td class="lbl">Adresse</td><td>{addr}</td></tr>
<tr><td class="lbl">Téléphone</td><td>{phone}</td></tr>
<tr><td class="lbl">Email</td><td>{email}</td></tr>
</table>
<h2>Informations sur le système de facturation (SFE)</h2>
<table>
<tr><td class="lbl">Nom du logiciel</td><td>best-erp</td></tr>
<tr><td class="lbl">Version du logiciel</td><td>{ver}</td></tr>
<tr><td class="lbl">Fabricant / éditeur</td><td>{name}</td></tr>
<tr><td class="lbl">Pays d'origine</td><td>Bénin</td></tr>
<tr><td class="lbl">Système d'exploitation</td><td>Windows</td></tr>
<tr><td class="lbl">Types de factures</td><td>FV (vente), FA (avoir)</td></tr>
<tr><td class="lbl">Groupes d'impôt gérés</td><td>A (EXO), B (TAX 18%)</td></tr>
<tr><td class="lbl">AIB</td><td>OUI (groupe A — 1%)</td></tr>
</table>
<h2>Annexe 2 — Factures de test ({ntests}/20 certifiées)</h2>
<table><tr><th>N° test</th><th>Type</th><th>Statut</th><th>Code MECeF DGI</th></tr>{rows}</table>
<h2>Annexe 3 — Factures de test certifiées (code QR)</h2>
<p>Chaque page suivante correspond à une facture de test certifiée —
imprimez ce document ou capturez chaque page pour le dossier,
puis envoi à <b>emecefbenin@finances.bj</b>.</p>
{pages}
</body></html>"#,
        name = g("name"),
        regime = g("tax_regime"),
        ifu = s.ifu,
        rccm = g("rccm"),
        dept = g("department"),
        city = g("city"),
        arr = g("arrondissement"),
        qip = g("qip"),
        addr = g("address"),
        phone = g("phone"),
        email = g("email"),
        ver = env!("CARGO_PKG_VERSION"),
        ntests = tests
            .iter()
            .filter(|t| t.get::<&str, _>("status") == "done")
            .count(),
        rows = rows,
        pages = pages,
    );

    Ok((
        [(
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"auto-declaration-sfe.html\"".to_string(),
        )],
        html,
    ))
}

fn esc_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Thousands-separated FCFA amount for printed test invoices.
fn fmt_fcfa(v: f64) -> String {
    let i = v.round() as i64;
    let s = i.abs().to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(ch);
    }
    if i < 0 {
        out.insert(0, '-');
    }
    out
}

fn fmt_qty(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}
