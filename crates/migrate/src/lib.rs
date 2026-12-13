//! best-migrate — source-agnostic import framework.
//!
//! Design: every legacy source (Prun-Stock HFSQL files, Excel/CSV exports,
//! other ERP dumps, JSON, SQL dumps) is an `SourceAdapter` emitting normalized
//! `Record`s tagged by `EntityKind`. A `Pipeline` maps records onto the
//! best-erp API / database with per-item results, so imports are resumable,
//! auditable and repeatable from ANY source — not just Prun-Stock.

pub mod adapters;
mod pipeline;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Normalized entity kinds a source can emit — aligned with domain entities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Client,
    Supplier,
    Product,
    ProductFamily,
    Invoice,
    InvoiceLine,
    Payment,
    StockMovement,
    User,
    Other,
}

/// One imported row, normalized.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub kind: EntityKind,
    /// Stable key inside the source (e.g. NumClient) — used for dedup/resume.
    pub source_key: Option<String>,
    /// Field map; adapters may keep original column names or pre-map.
    pub fields: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Error)]
pub enum MigrateError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("csv: {0}")]
    Csv(#[from] csv::Error),
    #[error("format: {0}")]
    Format(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
}

/// A readable legacy data source.
pub trait SourceAdapter {
    fn kind(&self) -> &'static str;
    /// Stream records; `entity_hint` narrows to one logical file/table when the
    /// source contains several.
    fn records(
        &self,
        entity_hint: Option<EntityKind>,
    ) -> Result<Box<dyn Iterator<Item = Result<Record, MigrateError>>>, MigrateError>;
}

pub use pipeline::{DryRunSink, ImportOutcome, ItemResult, ItemStatus, Pipeline, Sink};
