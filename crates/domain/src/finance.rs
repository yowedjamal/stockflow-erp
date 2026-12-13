use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Expense — was DEPENSES (1.9 MB in prod).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Expense {
    pub id: Uuid,
    pub date: NaiveDate, // was DateDepc
    pub label: String,
    pub amount: Decimal,
    pub source_id: Option<Uuid>, // funding source
    pub charge_type_id: Option<Uuid>,
    pub recorded_by: Uuid,
}

/// Charge category + operations — was CHARGE/TYPE_CHARGE/OPERATIONCHARGE.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChargeType {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChargeOperation {
    pub id: Uuid,
    pub charge_type_id: Uuid,
    pub date: NaiveDate,
    pub amount: Decimal,                           // was montantcCharge
    pub entered_at: chrono::DateTime<chrono::Utc>, // was SaisiLe
    pub label: String,
}

/// Bank/treasury operation — was OPERATIONS + BANQUE + SOURCE(S).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreasuryOperation {
    pub id: Uuid,
    pub date: NaiveDate, // was DateOp
    pub label: String,
    pub amount: Decimal, // signed
    pub source_id: Option<Uuid>,
    pub bank_id: Option<Uuid>,
    pub recorded_by: Uuid,
}

/// Funding source — was SOURCE / SOURCEFINANCE / TYPE_SOURCE.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundingSource {
    pub id: Uuid,
    pub name: String, // was nomSource / nomSourceE
    pub source_type_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundingSourceType {
    pub id: Uuid,
    pub name: String,
}

/// Cash-funded restocking — was APPROVISIONNEMENT
/// (SoldeAvant / MontantAppro / SoldeApres).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CashReplenishment {
    pub id: Uuid,
    pub date: NaiveDate,
    pub time: String, // was HeureAppro
    pub balance_before: Decimal,
    pub amount: Decimal,
    pub balance_after: Decimal,
    pub recorded_by: Uuid,
}
