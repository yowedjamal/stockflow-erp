use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use best_domain::{AuditAction, Module, Permission};
use serde::Deserialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::audit;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

#[derive(FromRow, serde::Serialize)]
pub struct ProductRow {
    id: String,
    reference: String,
    name: String,
    family_id: Option<String>,
    sale_price: String,
    tax_group: String,
    is_active: i64,
}

pub async fn list(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<ProductRow>>, ApiError> {
    auth.require(Module::Catalog, Permission::Read)?;
    let rows = sqlx::query_as::<_, ProductRow>(
        "SELECT id, reference, name, family_id, CAST(sale_price AS TEXT) AS sale_price, tax_group, is_active
         FROM products WHERE is_active = 1 ORDER BY name",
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
) -> Result<Json<ProductRow>, ApiError> {
    auth.require(Module::Catalog, Permission::Read)?;
    let row = sqlx::query_as::<_, ProductRow>(
        "SELECT id, reference, name, family_id, CAST(sale_price AS TEXT) AS sale_price, tax_group, is_active
         FROM products WHERE id = ?1",
    )
    .bind(id.to_string())
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
    .ok_or(ApiError(StatusCode::NOT_FOUND, "product not found"))?;
    Ok(Json(row))
}

#[derive(Deserialize)]
pub struct ProductInput {
    reference: String,
    name: String,
    family_id: Option<Uuid>,
    sale_price: rust_decimal::Decimal,
    tax_group: best_domain::TaxGroup,
}

pub async fn create(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<ProductInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Catalog, Permission::Create)?;
    let id = Uuid::new_v4();
    let group = serde_json::to_value(input.tax_group)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "B".into());
    sqlx::query(
        "INSERT INTO products (id, reference, name, family_id, sale_price, tax_group)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )
    .bind(id.to_string())
    .bind(&input.reference)
    .bind(&input.name)
    .bind(input.family_id.map(|f| f.to_string()))
    .bind(input.sale_price.to_string())
    .bind(&group)
    .execute(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::CONFLICT, "reference already exists"))?;
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Create,
        "product",
        Some(id),
        serde_json::json!({"reference": input.reference}),
    )
    .await;
    Ok(Json(serde_json::json!({"id": id})))
}

pub async fn update(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Json(input): Json<ProductInput>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Catalog, Permission::Update)?;
    let group = serde_json::to_value(input.tax_group)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "B".into());
    let n = sqlx::query(
        "UPDATE products SET reference=?1, name=?2, family_id=?3, sale_price=?4, tax_group=?5
         WHERE id=?6",
    )
    .bind(&input.reference)
    .bind(&input.name)
    .bind(input.family_id.map(|f| f.to_string()))
    .bind(input.sale_price.to_string())
    .bind(&group)
    .bind(id.to_string())
    .execute(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
    .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "product not found"));
    }
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Update,
        "product",
        Some(id),
        serde_json::json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Soft delete — `is_active = 0`, keeps history.
pub async fn delete(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    auth.require(Module::Catalog, Permission::Delete)?;
    let n = sqlx::query("UPDATE products SET is_active = 0 WHERE id = ?1")
        .bind(id.to_string())
        .execute(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
        .rows_affected();
    if n == 0 {
        return Err(ApiError(StatusCode::NOT_FOUND, "product not found"));
    }
    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Delete,
        "product",
        Some(id),
        serde_json::json!({}),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}
