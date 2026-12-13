//! Company profile + first-run setup status — drives the onboarding wizard.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use best_domain::{AuditAction, Module, Permission};
use serde::Deserialize;
use uuid::Uuid;

use super::shared::to_json;
use crate::audit;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

/// GET /company — the fiche société (used by invoice headers + declaration).
pub async fn get(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Admin, Permission::Read)?;
    let row = sqlx::query("SELECT * FROM company LIMIT 1")
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(
        row.as_ref().map(to_json).unwrap_or(serde_json::Value::Null),
    ))
}

#[derive(Deserialize)]
pub struct CompanyInput {
    name: String,
    ifu: Option<String>,
    rccm: Option<String>,
    tax_regime: Option<String>,
    address: Option<String>,
    department: Option<String>,
    city: Option<String>,
    arrondissement: Option<String>,
    qip: Option<String>,
    phone: Option<String>,
    email: Option<String>,
}

/// PUT /company — upsert the single company row.
pub async fn put(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<CompanyInput>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Admin, Permission::Admin)?;
    let exists: Option<String> = sqlx::query_scalar("SELECT id FROM company LIMIT 1")
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    let row_id = exists.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
    if exists.is_some() {
        sqlx::query(
            "UPDATE company SET name=?1, ifu=?2, rccm=?3, tax_regime=?4, address=?5,
                department=?6, city=?7, arrondissement=?8, qip=?9, phone=?10, email=?11
             WHERE id=?12",
        )
    } else {
        sqlx::query(
            "INSERT INTO company (id, name, ifu, rccm, tax_regime, address,
                department, city, arrondissement, qip, phone, email)
             VALUES (?12, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
    }
    .bind(&input.name)
    .bind(input.ifu.as_deref().unwrap_or_default())
    .bind(input.rccm.as_deref().unwrap_or_default())
    .bind(input.tax_regime.as_deref().unwrap_or_default())
    .bind(input.address.as_deref().unwrap_or_default())
    .bind(input.department.as_deref().unwrap_or_default())
    .bind(input.city.as_deref().unwrap_or_default())
    .bind(input.arrondissement.as_deref().unwrap_or_default())
    .bind(input.qip.as_deref().unwrap_or_default())
    .bind(input.phone.as_deref().unwrap_or_default())
    .bind(input.email.as_deref().unwrap_or_default())
    .bind(&row_id)
    .execute(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Update,
        "company",
        None,
        serde_json::json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// GET /setup/status — what the onboarding wizard still needs.
pub async fn setup_status(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    let company_configured: bool =
        sqlx::query_scalar("SELECT COUNT(*) > 0 FROM company WHERE name != '' AND ifu != ''")
            .fetch_one(&state.pool)
            .await
            .map_err(|_| bad())?;
    let has_clients: bool = sqlx::query_scalar("SELECT COUNT(*) > 0 FROM clients")
        .fetch_one(&state.pool)
        .await
        .map_err(|_| bad())?;
    let has_products: bool = sqlx::query_scalar("SELECT COUNT(*) > 0 FROM products")
        .fetch_one(&state.pool)
        .await
        .map_err(|_| bad())?;
    let fiscal_enabled: bool = sqlx::query_scalar(
        "SELECT COUNT(*) > 0 FROM fiscal_settings WHERE enabled = 1 AND api_token != ''",
    )
    .fetch_one(&state.pool)
    .await
    .map_err(|_| bad())?;
    let imports: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM import_batches")
        .fetch_one(&state.pool)
        .await
        .map_err(|_| bad())?;
    let _ = auth;
    Ok(Json(serde_json::json!({
        "company_configured": company_configured,
        "has_clients": has_clients,
        "has_products": has_products,
        "fiscal_enabled": fiscal_enabled,
        "import_batches": imports,
        "needs_onboarding": !company_configured,
    })))
}
