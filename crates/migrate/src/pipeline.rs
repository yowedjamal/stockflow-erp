//! Import pipeline: adapter records → per-item outcomes.
//! Sink-agnostic for now: a `Sink` trait is provided; the HTTP/DB sink that
//! pushes into best-server plugs in next iteration.

use serde::Serialize;

use crate::{MigrateError, Record, SourceAdapter};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    Imported,
    SkippedDuplicate,
    Rejected,
    Error,
}

#[derive(Debug, Serialize)]
pub struct ItemResult {
    pub source_key: Option<String>,
    pub status: ItemStatus,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ImportOutcome {
    pub total: usize,
    pub imported: usize,
    pub skipped: usize,
    pub rejected: usize,
    pub errors: usize,
    pub items: Vec<ItemResult>,
}

/// Destination for imported records. Implementations: `HttpSink` (calls the
/// best-server API — preferred, reuses validation+audit) and `DryRunSink`.
pub trait Sink {
    fn accept(&mut self, record: &Record) -> Result<ItemStatus, MigrateError>;
}

/// Dry-run sink: validates shape only; nothing written.
pub struct DryRunSink {
    pub require_key: bool,
}

impl Sink for DryRunSink {
    fn accept(&mut self, record: &Record) -> Result<ItemStatus, MigrateError> {
        if self.require_key && record.source_key.is_none() {
            return Ok(ItemStatus::Rejected);
        }
        Ok(ItemStatus::Imported)
    }
}

pub struct Pipeline<'a> {
    pub source: &'a dyn SourceAdapter,
    pub sink: &'a mut dyn Sink,
}

impl<'a> Pipeline<'a> {
    pub fn run(
        &mut self,
        entity_hint: Option<crate::EntityKind>,
    ) -> Result<ImportOutcome, MigrateError> {
        let mut out = ImportOutcome {
            total: 0,
            imported: 0,
            skipped: 0,
            rejected: 0,
            errors: 0,
            items: Vec::new(),
        };
        for rec in self.source.records(entity_hint)? {
            out.total += 1;
            match rec {
                Err(e) => {
                    out.errors += 1;
                    out.items.push(ItemResult {
                        source_key: None,
                        status: ItemStatus::Error,
                        error: Some(e.to_string()),
                    });
                }
                Ok(r) => match self.sink.accept(&r) {
                    Ok(status) => {
                        match status {
                            ItemStatus::Imported => out.imported += 1,
                            ItemStatus::SkippedDuplicate => out.skipped += 1,
                            ItemStatus::Rejected => out.rejected += 1,
                            ItemStatus::Error => out.errors += 1,
                        }
                        out.items.push(ItemResult {
                            source_key: r.source_key,
                            status,
                            error: None,
                        });
                    }
                    Err(e) => {
                        out.errors += 1;
                        out.items.push(ItemResult {
                            source_key: r.source_key,
                            status: ItemStatus::Error,
                            error: Some(e.to_string()),
                        });
                    }
                },
            }
        }
        Ok(out)
    }
}
