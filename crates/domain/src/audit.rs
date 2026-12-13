use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Append-only audit event — replaces Journal*, JournalIdentification,
/// JournalOperation, EVENEMENTS and the *JNL tables with one stream.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub id: Uuid,
    pub at: DateTime<Utc>,
    pub user_id: Option<Uuid>,
    pub action: AuditAction,
    pub entity_type: String, // "invoice", "stock_movement", …
    pub entity_id: Option<Uuid>,
    pub detail: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditAction {
    Login,
    LoginFailed,
    Logout,
    Create,
    Update,
    Delete,
    Void,
    Print,
    Export,
    FiscalNormalize,
    Import,
    PermissionDenied,
}
