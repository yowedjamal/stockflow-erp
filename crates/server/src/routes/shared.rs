use axum::http::StatusCode;
use sqlx::sqlite::{SqliteRow, SqliteTransaction};
use sqlx::{Column, Row};

use crate::auth::ApiError;

/// Serialize a whole row to a JSON object (string-typed values).
pub fn to_json(r: &SqliteRow) -> serde_json::Value {
    let mut m = serde_json::Map::new();
    for (i, c) in r.columns().iter().enumerate() {
        let v: Option<String> = r.try_get(i).ok().flatten();
        m.insert(c.name().to_string(), serde_json::Value::from(v));
    }
    serde_json::Value::Object(m)
}

/// Transaction-safe document numbering — replaces the legacy manual
/// NumFacture/NumDevis counters. Sequence key: (doc_kind, prefix, fiscal_year).
pub async fn next_number(
    tx: &mut SqliteTransaction<'_>,
    doc_kind: &str,
    prefix: &str,
    year: &str,
) -> Result<i64, ApiError> {
    let bad = || ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error");
    sqlx::query(
        "INSERT INTO number_sequences (doc_kind, prefix, fiscal_year, next_value)
         VALUES (?1, ?2, ?3, 2)
         ON CONFLICT (doc_kind, prefix, fiscal_year) DO UPDATE SET next_value = next_value + 1",
    )
    .bind(doc_kind)
    .bind(prefix)
    .bind(year)
    .execute(&mut **tx)
    .await
    .map_err(|_| bad())?;
    sqlx::query_scalar(
        "SELECT next_value - 1 FROM number_sequences WHERE doc_kind=?1 AND prefix=?2 AND fiscal_year=?3",
    )
    .bind(doc_kind)
    .bind(prefix)
    .bind(year)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| bad())
}
