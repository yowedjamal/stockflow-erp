use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::fiscal::InvoiceTotals;

/// Invoice type — legacy TYPEFACTURE drives the document number prefix
/// (evidence: invoice printed as `FA00000098`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvoiceType {
    pub id: Uuid,
    pub name: String,
    pub prefix: String, // "FA", "AV", "TK"…
}

/// Lifecycle of every sales document. `Voided` replaces the legacy *SUPPR
/// tombstone tables: the document stays, voided, with an audit trail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocStatus {
    Draft,
    Confirmed,
    Normalized, // fiscally certified (MECeF)
    PartiallyPaid,
    Paid,
    Voided,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    Open,
    PartiallyDelivered,
    Delivered,
    Invoiced,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quote {
    pub id: Uuid,
    pub number: String, // was Devis.NumDevis
    pub client_id: Uuid,
    pub date: NaiveDate,
    pub status: DocStatus,
    pub lines: Vec<QuoteLine>,
    pub total_ttc: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteLine {
    pub id: Uuid,
    pub product_id: Option<Uuid>,
    pub label: String,
    pub quantity: Decimal,
    pub unit_price: Decimal,
    pub discount: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Order {
    pub id: Uuid,
    pub number: String, // was Commandes.NumCommande
    pub client_id: Uuid,
    pub quote_id: Option<Uuid>,
    pub status: OrderStatus, // was EtatCommande
    pub date: NaiveDate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Invoice {
    pub id: Uuid,
    pub number: String,              // FA00000098 — generated from InvoiceType prefix + year seq
    pub reference: Option<String>,   // was reffacture
    pub ticket_reference: Option<String>, // was referenceTicket
    pub type_id: Uuid,
    pub client_id: Uuid,
    pub agent_id: Option<Uuid>,      // seller printed on invoice ("Vendeur:")
    pub order_id: Option<Uuid>,
    pub billing_address_id: Option<Uuid>,
    pub shipping_address_id: Option<Uuid>,
    pub delivery_mode_id: Option<Uuid>,
    pub date: NaiveDate,
    pub status: DocStatus,
    pub is_credit_note: bool,        // merges Avoir into one document model
    pub credit_note_of: Option<Uuid>,
    pub totals: InvoiceTotals,
    pub aib_applies: bool,
    pub certification_id: Option<Uuid>, // -> FiscalCertification once normalized
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub voided_at: Option<DateTime<Utc>>,
    pub void_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvoiceLine {
    pub id: Uuid,
    pub invoice_id: Uuid,
    pub product_id: Option<Uuid>,
    pub reference: Option<String>, // was LigneFac.Reference
    pub label: String,             // was LibProd
    pub quantity: Decimal,
    pub unit_price: Decimal,
    pub discount: Decimal,
    pub tax_group: crate::fiscal::TaxGroup,
    pub sort: u32,
}
