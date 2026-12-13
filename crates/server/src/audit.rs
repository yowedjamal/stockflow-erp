use best_domain::AuditAction;
use sqlx::SqlitePool;
use uuid::Uuid;

/// Append one immutable audit event — the modern Journal*/EVENEMENTS replacement.
pub async fn record(
    pool: &SqlitePool,
    user_id: Option<Uuid>,
    action: AuditAction,
    entity_type: &str,
    entity_id: Option<Uuid>,
    detail: serde_json::Value,
) {
    let _ = sqlx::query(
        "INSERT INTO audit_events (id, at, user_id, action, entity_type, entity_id, detail)
         VALUES (?1, datetime('now'), ?2, ?3, ?4, ?5, ?6)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(user_id.map(|u| u.to_string()))
    .bind(
        serde_json::to_value(action)
            .unwrap_or_default()
            .as_str()
            .unwrap_or("unknown")
            .to_string(),
    )
    .bind(entity_type)
    .bind(entity_id.map(|u| u.to_string()))
    .bind(detail.to_string())
    .execute(pool)
    .await;
}
