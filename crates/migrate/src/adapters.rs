//! Built-in source adapters.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::{EntityKind, MigrateError, Record, SourceAdapter};

/// Generic CSV/TSV folder adapter: one file per entity, first row = headers.
/// Works for any source able to export CSV (Excel, other ERPs, hand-built).
pub struct CsvDir {
    pub dir: PathBuf,
    pub delimiter: u8,
    /// filename-stem → entity kind mapping; unmapped stems => EntityKind::Other.
    pub map: HashMap<String, EntityKind>,
}

impl SourceAdapter for CsvDir {
    fn kind(&self) -> &'static str {
        "csv_dir"
    }

    fn records(
        &self,
        entity_hint: Option<EntityKind>,
    ) -> Result<Box<dyn Iterator<Item = Result<Record, MigrateError>>>, MigrateError> {
        let mut files: Vec<(EntityKind, PathBuf)> = Vec::new();
        for entry in std::fs::read_dir(&self.dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("csv") {
                continue;
            }
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let kind = self
                .map
                .get(&stem.to_lowercase())
                .copied()
                .unwrap_or(EntityKind::Other);
            if let Some(h) = entity_hint {
                if h != kind {
                    continue;
                }
            }
            files.push((kind, path));
        }

        let delimiter = self.delimiter;
        let iter = files.into_iter().flat_map(move |(kind, path)| {
            let recs: Vec<Result<Record, MigrateError>> = (|| {
                let mut rdr = csv::ReaderBuilder::new()
                    .delimiter(delimiter)
                    .from_path(&path)?;
                let headers = rdr.headers()?.clone();
                let mut out = Vec::new();
                for r in rdr.records() {
                    let r = match r {
                        Ok(r) => r,
                        Err(e) => {
                            out.push(Err(MigrateError::Csv(e)));
                            continue;
                        }
                    };
                    let mut fields = serde_json::Map::new();
                    for (i, h) in headers.iter().enumerate() {
                        fields.insert(
                            h.to_string(),
                            serde_json::Value::from(r.get(i).unwrap_or_default()),
                        );
                    }
                    let source_key = fields
                        .get("id")
                        .or_else(|| fields.get("number"))
                        .or_else(|| fields.get("NumClient"))
                        .or_else(|| fields.get("reference"))
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    out.push(Ok(Record {
                        kind,
                        source_key,
                        fields,
                    }));
                }
                Ok::<_, MigrateError>(out)
            })()
            .unwrap_or_else(|e| vec![Err(e)]);
            recs.into_iter()
        });
        Ok(Box::new(iter))
    }
}

/// Prun-Stock HFSQL Classic adapter.
///
/// Status: STUB. `.FIC` files are compressed/indexed by the proprietary
/// HFSQL engine — the header carries a `PCS` signature + the analysis GUID
/// (cross-checked against `Prun-Stock.REP`). Two supported paths:
///
///   1. Preferred: install the PC SOFT **HFSQL ODBC driver / WDMAP** on the
///      machine hosting the data, export each table to CSV, then feed this
///      `CsvDir` adapter with the entity mapping below.
///   2. Write a native .FIC reader — significant format work, deferred.
///
/// Known entity mapping for the Prun-Stock 90-file schema:
///   Client→Client, Fournisseur→Supplier, Produit→Product, Famille→ProductFamily,
///   Facture→Invoice, LigneFac→InvoiceLine, Reglement→Payment,
///   UTILISATEUR→User, MOUVEMENT/MvtStock→StockMovement.
pub struct HfsqlExport {
    pub dir: PathBuf,
}

impl HfsqlExport {
    /// Suggested filename→entity mapping for a Prun-Stock CSV export.
    pub fn entity_map() -> HashMap<String, EntityKind> {
        HashMap::from([
            ("client".into(), EntityKind::Client),
            ("fournisseur".into(), EntityKind::Supplier),
            ("produit".into(), EntityKind::Product),
            ("famille".into(), EntityKind::ProductFamily),
            ("facture".into(), EntityKind::Invoice),
            ("lignefac".into(), EntityKind::InvoiceLine),
            ("reglement".into(), EntityKind::Payment),
            ("utilisateur".into(), EntityKind::User),
            ("mouvement".into(), EntityKind::StockMovement),
            ("mvtstock".into(), EntityKind::StockMovement),
        ])
    }
}

impl SourceAdapter for HfsqlExport {
    fn kind(&self) -> &'static str {
        "hfsql_export"
    }

    fn records(
        &self,
        entity_hint: Option<EntityKind>,
    ) -> Result<Box<dyn Iterator<Item = Result<Record, MigrateError>>>, MigrateError> {
        // Consume an exported CSV folder produced via the HFSQL ODBC driver.
        let csv = CsvDir {
            dir: self.dir.clone(),
            delimiter: b';', // French Excel convention
            map: Self::entity_map(),
        };
        csv.records(entity_hint)
    }
}

/// Placeholder for adapters to write: sql_dump, excel, json_lines, odbc_live…
pub fn list_builtin() -> Vec<&'static str> {
    vec!["csv_dir", "hfsql_export (via ODBC CSV export)"]
}

#[allow(dead_code)]
fn _assert_send_sync() {
    fn f<T: SourceAdapter>() {}
    f::<CsvDir>();
    f::<HfsqlExport>();
    let _ = Path::new("");
}
