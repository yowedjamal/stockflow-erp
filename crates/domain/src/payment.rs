use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentMode {
    pub id: Uuid,
    pub name: String, // was ModeReglement
    pub is_cash: bool,
    pub bank_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bank {
    pub id: Uuid,
    pub name: String,
    pub account: Option<String>,
}

/// A payment against an invoice — was Reglement + HistoReglement.
/// `history` rows make payment edits auditable instead of duplicating rows.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Payment {
    pub id: Uuid,
    pub number: String, // was NumReglement
    pub invoice_id: Uuid,
    pub mode_id: Uuid,
    pub bank_id: Option<Uuid>,
    pub amount: Decimal,
    pub date: NaiveDate,
    pub instrument_ref: Option<String>, // "N° Moyen paiement" on printed invoice
    pub comment: Option<String>,
    pub recorded_by: Uuid,
    pub voided_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentSlip {
    pub id: Uuid,
    pub number: String, // was Bordereau.numeroBordereau — 3.4 MB table in prod
    pub date: NaiveDate,
    pub bank_id: Option<Uuid>,
    pub total: Decimal,
}

/// Installment plan — legacy ECHEANCIER → DETAILSECHEANCIER → ECHEANCE.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaymentSchedule {
    pub id: Uuid,
    pub invoice_id: Uuid,
    pub date: NaiveDate,
    pub total: Decimal,
    pub interest_rate: Decimal, // was tauxInteret
    pub installments: Vec<Installment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Installment {
    pub id: Uuid,
    pub number: u32, // was NumEcheance
    pub due_date: NaiveDate,
    pub amount: Decimal,
    pub paid_at: Option<NaiveDate>,
    pub notes: Option<String>,
}

/// Cash deposit/withdrawal — was VERSEMENT.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Deposit {
    pub id: Uuid,
    pub date: NaiveDate,
    pub amount: Decimal,
    pub destination: String,
    pub recorded_by: Uuid,
}

/// Till session — legacy OP_CAISSE (DateHeureOuverture/Fermeture) + Caisse.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TillSession {
    pub id: Uuid,
    pub till_id: Uuid,
    pub opened_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
    pub opening_float: Decimal, // fond de caisse — REQ_FondCaisse
    pub closing_counted: Option<Decimal>,
    pub closing_expected: Option<Decimal>,
    pub opened_by: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Till {
    pub id: Uuid,
    pub code: String, // was CodeCaisse
    pub name: String,
}
