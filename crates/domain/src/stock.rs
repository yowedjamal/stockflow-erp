use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Stock balance per product — replaces Stock + StockInitial + StockJournalier.
/// `physical` was QteEnStock; `virtual` (committed-not-yet-shipped) was QteStockVirtuel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockLevel {
    pub product_id: Uuid,
    pub physical: Decimal,
    pub reserved: Decimal,
}

/// ONE movement ledger — collapses the legacy MOUVEMENT, MvtStock,
/// ENTRE and SORTIE tables into a single auditable stream.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockMovement {
    pub id: Uuid,
    pub product_id: Uuid,
    pub kind: MovementKind,
    pub reason_id: Option<Uuid>,             // was MotifSortieStock
    pub quantity: Decimal,                   // signed: +in / -out
    pub document_type: Option<DocumentKind>, // source document, e.g. invoice
    pub document_id: Option<Uuid>,
    pub operation_no: Option<String>, // was NUmOperation
    pub warehouse: Option<String>,    // was Magasin
    pub at: DateTime<Utc>,
    pub recorded_by: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MovementKind {
    Receipt,    // EntreeStock
    Issue,      // SortieStock
    Adjustment, // inventaire correction
    Return,
    Transfer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentKind {
    Invoice,
    CreditNote,
    PurchaseReceipt,
    StockIssue,
    Inventory,
    Manual,
}

/// Goods receipt — was EntreeStock/LigneEntree.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoodsReceipt {
    pub id: Uuid,
    pub number: String, // was NumEntree / CodeEntree
    pub supplier_id: Option<Uuid>,
    pub date: NaiveDate,
    pub status: DocStatusLike,
    pub lines: Vec<ReceiptLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceiptLine {
    pub id: Uuid,
    pub product_id: Uuid,
    pub quantity: Decimal,
    pub unit_cost: Decimal,
}

/// Stock issue (consumption/internal) — was SortieStock/LigneSortie + MotifSortieStock.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockIssue {
    pub id: Uuid,
    pub number: String, // was NumSortie
    pub reason_id: Uuid,
    pub date: NaiveDate,
    pub status: DocStatusLike,
    pub lines: Vec<IssueLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IssueLine {
    pub id: Uuid,
    pub product_id: Uuid,
    pub quantity: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IssueReason {
    pub id: Uuid,
    pub code: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocStatusLike {
    Draft,
    Posted,
    Voided,
}

/// Inventory session — was INVENTAIRE/INVENTAIRE_PRODUIT (EtatInventaire).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InventorySession {
    pub id: Uuid,
    pub started_at: NaiveDate,       // was DebutInventaire
    pub ended_at: Option<NaiveDate>, // was FinInventaire
    pub state: InventoryState,
    pub lines: Vec<InventoryLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InventoryState {
    Open,
    Counting,
    Closed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InventoryLine {
    pub id: Uuid,
    pub product_id: Uuid,
    pub expected: Decimal, // stock théorique — was StockDebut snapshot
    pub counted: Option<Decimal>,
}
