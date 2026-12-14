//! In-app import wizard — the onboarding flow: "quelle appli utilisez-vous ?"
//! → pick a source adapter → point at the export folder → background batch
//! with per-item results (`import_batches` + `import_items`).
//!
//! Async bridge: adapters are sync iterators, sqlx is async — the batch runs
//! on a dedicated std::thread driving a current-thread runtime, so each
//! record is inserted through the pool inside `rt.block_on`.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use best_domain::{AuditAction, Module, Permission};
use best_migrate::adapters::{CsvDir, HfsqlExport};
use best_migrate::{EntityKind, Record, SourceAdapter};
use serde::Deserialize;
use sqlx::SqlitePool;
use uuid::Uuid;

use super::shared::to_json;
use crate::audit;
use crate::auth::{ApiError, AuthUser};
use crate::state::AppState;

/// GET /import/sources — the wizard's first step.
pub async fn sources(auth: AuthUser) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Admin, Permission::Read)?;
    Ok(Json(serde_json::json!({
        "sources": [
            {
                "id": "hfsql_export",
                "label": "Application WinDev / HyperFileSQL",
                "hint": "Pour les applications WinDev : exporter les tables .FIC en CSV via le pilote ODBC PC SOFT ou WDMAP, puis indiquer le dossier d'export.",
                "fields": [{"name": "path", "label": "Dossier d'export CSV", "kind": "dir"}],
            },
            {
                "id": "csv_sage",
                "label": "Sage / Saari / Ciel / EBP",
                "hint": "Exporter les fichiers clients, fournisseurs et articles en CSV depuis le logiciel (Fichier → Exporter), puis choisir le dossier.",
                "fields": [{"name": "path", "label": "Dossier CSV", "kind": "dir"}],
            },
            {
                "id": "csv_odoo",
                "label": "Odoo / Dolibarr / autre ERP",
                "hint": "Export CSV des contacts et produits — un fichier par entité, première ligne = en-têtes.",
                "fields": [{"name": "path", "label": "Dossier CSV", "kind": "dir"}],
            },
            {
                "id": "csv_dir",
                "label": "Excel / fichier CSV",
                "hint": "Un fichier CSV par entité (clients.csv, produits.csv…), première ligne = en-têtes, séparateur ; ou ,",
                "fields": [{"name": "path", "label": "Dossier CSV", "kind": "dir"}],
            },
        ],
        "entities": ["clients", "suppliers", "product_families", "products"],
    })))
}

#[derive(Deserialize)]
pub struct BatchInput {
    source: String, // csv_dir | hfsql_export
    path: String,
    entities: Option<Vec<String>>,
    dry_run: Option<bool>,
}

/// POST /import/batches — launch a batch; returns its id for polling.
pub async fn start_batch(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<BatchInput>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Admin, Permission::Create)?;
    if !std::path::Path::new(&input.path).is_dir() {
        return Err(ApiError(StatusCode::BAD_REQUEST, "path is not a directory"));
    }
    let kinds: Vec<EntityKind> = input
        .entities
        .unwrap_or_else(|| {
            ["clients", "suppliers", "product_families", "products"]
                .iter()
                .map(|s| s.to_string())
                .collect()
        })
        .iter()
        .filter_map(|s| match s.as_str() {
            "clients" => Some(EntityKind::Client),
            "suppliers" => Some(EntityKind::Supplier),
            "product_families" => Some(EntityKind::ProductFamily),
            "products" => Some(EntityKind::Product),
            _ => None,
        })
        .collect();
    if kinds.is_empty() {
        return Err(ApiError(StatusCode::BAD_REQUEST, "no entities selected"));
    }

    let batch_id = Uuid::new_v4();
    sqlx::query("INSERT INTO import_batches (id, source_kind, source_label) VALUES (?1, ?2, ?3)")
        .bind(batch_id.to_string())
        .bind(&input.source)
        .bind(&input.path)
        .execute(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;

    audit::record(
        &state.pool,
        Some(auth.user.id),
        AuditAction::Import,
        "import_batch",
        Some(batch_id),
        serde_json::json!({"source": input.source, "path": input.path}),
    )
    .await;

    let pool = state.pool.clone();
    let source = input.source.clone();
    let path = input.path.clone();
    let dry_run = input.dry_run.unwrap_or(false);
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("import rt");
        rt.block_on(run_batch(pool, batch_id, source, path, kinds, dry_run));
    });

    Ok(Json(serde_json::json!({"batch_id": batch_id})))
}

async fn run_batch(
    pool: SqlitePool,
    batch_id: Uuid,
    source: String,
    path: String,
    kinds: Vec<EntityKind>,
    dry_run: bool,
) {
    let dir = std::path::PathBuf::from(&path);
    let adapter: Box<dyn SourceAdapter> = match source.as_str() {
        "hfsql_export" => Box::new(HfsqlExport { dir }),
        _ => Box::new(CsvDir {
            dir,
            delimiter: b';',
            map: HfsqlExport::entity_map(),
        }),
    };

    let mut stats = serde_json::json!({"total": 0, "imported": 0, "skipped": 0, "errors": 0});
    for kind in kinds {
        let records = match adapter.records(Some(kind)) {
            Ok(r) => r,
            Err(e) => {
                log_item(
                    &pool,
                    batch_id,
                    kind,
                    None,
                    "error",
                    Some(e.to_string()),
                    None,
                )
                .await;
                stats["errors"] = serde_json::json!(stats["errors"].as_i64().unwrap_or(0) + 1);
                continue;
            }
        };
        for rec in records {
            stats["total"] = serde_json::json!(stats["total"].as_i64().unwrap_or(0) + 1);
            match rec {
                Err(e) => {
                    stats["errors"] = serde_json::json!(stats["errors"].as_i64().unwrap_or(0) + 1);
                    log_item(
                        &pool,
                        batch_id,
                        kind,
                        None,
                        "error",
                        Some(e.to_string()),
                        None,
                    )
                    .await;
                }
                Ok(r) => {
                    let outcome = if dry_run {
                        Ok("imported") // validated shape only
                    } else {
                        insert_record(&pool, &r).await
                    };
                    match outcome {
                        Ok(status) => {
                            let key = if status == "skipped" {
                                "skipped"
                            } else {
                                "imported"
                            };
                            stats[key] = serde_json::json!(stats[key].as_i64().unwrap_or(0) + 1);
                            log_item(
                                &pool,
                                batch_id,
                                kind,
                                r.source_key.as_deref(),
                                status,
                                None,
                                Some(&r),
                            )
                            .await;
                        }
                        Err(e) => {
                            stats["errors"] =
                                serde_json::json!(stats["errors"].as_i64().unwrap_or(0) + 1);
                            log_item(
                                &pool,
                                batch_id,
                                kind,
                                r.source_key.as_deref(),
                                "error",
                                Some(e),
                                Some(&r),
                            )
                            .await;
                        }
                    }
                }
            }
        }
    }

    sqlx::query(
        "UPDATE import_batches SET status='finished', finished_at=datetime('now'), stats=?1
         WHERE id=?2",
    )
    .bind(stats.to_string())
    .bind(batch_id.to_string())
    .execute(&pool)
    .await
    .ok();
}

async fn log_item(
    pool: &SqlitePool,
    batch_id: Uuid,
    kind: EntityKind,
    source_key: Option<&str>,
    status: &str,
    error: Option<String>,
    record: Option<&Record>,
) {
    sqlx::query(
        "INSERT INTO import_items (id, batch_id, entity_type, source_key, status, error, payload)
         VALUES (?1,?2,?3,?4,?5,?6,?7)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(batch_id.to_string())
    .bind(format!("{kind:?}").to_lowercase())
    .bind(source_key)
    .bind(status)
    .bind(error)
    .bind(
        record
            .map(|r| serde_json::json!(r.fields).to_string())
            .unwrap_or_else(|| "{}".into()),
    )
    .execute(pool)
    .await
    .ok();
}

fn f(r: &Record, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| {
        r.fields
            .iter()
            .find(|(h, _)| h.eq_ignore_ascii_case(k))
            .and_then(|(_, v)| v.as_str().map(str::to_string))
            .filter(|s| !s.is_empty())
    })
}

/// Insert one record into the right table; dedup on natural keys.
/// Returns "imported" | "skipped".
async fn insert_record(pool: &SqlitePool, r: &Record) -> Result<&'static str, String> {
    match r.kind {
        EntityKind::Client => {
            let name = f(r, &["name", "NomClient", "raison_sociale", "Nom"])
                .ok_or("client.name missing")?;
            let exists: Option<String> =
                sqlx::query_scalar("SELECT id FROM clients WHERE name = ?1")
                    .bind(&name)
                    .fetch_optional(pool)
                    .await
                    .map_err(|e| e.to_string())?;
            if exists.is_some() {
                return Ok("skipped");
            }
            let number = f(r, &["number", "NumClient", "code"])
                .unwrap_or_else(|| format!("IMP-{}", &Uuid::new_v4().to_string()[..8]));
            sqlx::query(
                "INSERT INTO clients (id, number, name, kind, ifu, phone, email)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&number)
            .bind(&name)
            .bind(f(r, &["kind", "TypeClient"]).unwrap_or_else(|| "private".into()))
            .bind(f(r, &["ifu", "IFU"]))
            .bind(f(r, &["phone", "TelClient", "telephone"]))
            .bind(f(r, &["email", "EmailClient"]))
            .execute(pool)
            .await
            .map_err(|e| e.to_string())?;
            Ok("imported")
        }
        EntityKind::Supplier => {
            let name = f(r, &["name", "NomFournisseur", "raison_sociale", "Nom"])
                .ok_or("supplier.name missing")?;
            let exists: Option<String> =
                sqlx::query_scalar("SELECT id FROM suppliers WHERE name = ?1")
                    .bind(&name)
                    .fetch_optional(pool)
                    .await
                    .map_err(|e| e.to_string())?;
            if exists.is_some() {
                return Ok("skipped");
            }
            let number = f(r, &["number", "NumFournisseur", "code"])
                .unwrap_or_else(|| format!("IMP-{}", &Uuid::new_v4().to_string()[..8]));
            sqlx::query(
                "INSERT INTO suppliers (id, number, name, phone, email, address)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&number)
            .bind(&name)
            .bind(f(r, &["phone", "TelFournisseur", "telephone"]))
            .bind(f(r, &["email", "EmailFournisseur"]))
            .bind(f(r, &["address", "AdresseFournisseur", "adresse"]))
            .execute(pool)
            .await
            .map_err(|e| e.to_string())?;
            Ok("imported")
        }
        EntityKind::ProductFamily => {
            let name =
                f(r, &["name", "NomFamille", "Famille", "Nom"]).ok_or("family.name missing")?;
            let code = f(r, &["code", "CodeFamille"])
                .unwrap_or_else(|| name.chars().take(8).collect::<String>().to_uppercase());
            let exists: Option<String> =
                sqlx::query_scalar("SELECT id FROM product_families WHERE code = ?1 OR name = ?2")
                    .bind(&code)
                    .bind(&name)
                    .fetch_optional(pool)
                    .await
                    .map_err(|e| e.to_string())?;
            if exists.is_some() {
                return Ok("skipped");
            }
            sqlx::query("INSERT INTO product_families (id, code, name) VALUES (?1, ?2, ?3)")
                .bind(Uuid::new_v4().to_string())
                .bind(&code)
                .bind(&name)
                .execute(pool)
                .await
                .map_err(|e| e.to_string())?;
            Ok("imported")
        }
        EntityKind::Product => {
            let name = f(r, &["name", "NomProduit", "Designation", "Libelle"])
                .ok_or("product.name missing")?;
            let reference = f(r, &["reference", "RefProduit", "CodeProduit", "code"])
                .unwrap_or_else(|| format!("IMP-{}", &Uuid::new_v4().to_string()[..8]));
            let exists: Option<String> =
                sqlx::query_scalar("SELECT id FROM products WHERE reference = ?1")
                    .bind(&reference)
                    .fetch_optional(pool)
                    .await
                    .map_err(|e| e.to_string())?;
            if exists.is_some() {
                return Ok("skipped");
            }
            let price = f(r, &["sale_price", "PrixVente", "prix", "price"])
                .and_then(|s| s.replace(' ', "").replace(',', ".").parse::<f64>().ok())
                .unwrap_or_default();
            sqlx::query(
                "INSERT INTO products (id, reference, name, sale_price, tax_group)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&reference)
            .bind(&name)
            .bind(price.to_string())
            .bind(f(r, &["tax_group", "GroupeImposition"]).unwrap_or_else(|| "B".into()))
            .execute(pool)
            .await
            .map_err(|e| e.to_string())?;
            Ok("imported")
        }
        _ => Ok("skipped"), // documents/payments: phase 2
    }
}

/// GET /import/batches — history.
pub async fn batches(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Admin, Permission::Read)?;
    let rows = sqlx::query("SELECT * FROM import_batches ORDER BY started_at DESC LIMIT 100")
        .fetch_all(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(
        serde_json::json!({"batches": rows.iter().map(to_json).collect::<Vec<_>>()}),
    ))
}

/// GET /import/batches/{id} — batch detail + per-item results.
pub async fn batch_detail(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require(Module::Admin, Permission::Read)?;
    let batch = sqlx::query("SELECT * FROM import_batches WHERE id = ?1")
        .bind(id.to_string())
        .fetch_optional(&state.pool)
        .await
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?
        .ok_or(ApiError(StatusCode::NOT_FOUND, "batch not found"))?;
    let items = sqlx::query(
        "SELECT entity_type, source_key, status, error FROM import_items
         WHERE batch_id = ?1 ORDER BY rowid LIMIT 1000",
    )
    .bind(id.to_string())
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "db error"))?;
    Ok(Json(serde_json::json!({
        "batch": to_json(&batch),
        "items": items.iter().map(to_json).collect::<Vec<_>>(),
    })))
}
