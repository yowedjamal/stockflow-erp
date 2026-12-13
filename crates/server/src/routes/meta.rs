use axum::Json;
use serde::Serialize;

#[derive(Serialize)]
pub struct Health {
    status: &'static str,
    version: &'static str,
}

pub async fn health() -> Json<Health> {
    Json(Health {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    })
}

/// Module manifest — drives the client navigation tree.
/// Mirrors the legacy MODULE table, normalized to a fixed enum.
pub async fn modules() -> Json<Vec<ModuleInfo>> {
    Json(vec![
        ModuleInfo {
            id: "catalog",
            label: "Catalogue",
        },
        ModuleInfo {
            id: "tiers",
            label: "Tiers",
        },
        ModuleInfo {
            id: "sales",
            label: "Ventes",
        },
        ModuleInfo {
            id: "pos",
            label: "Caisse",
        },
        ModuleInfo {
            id: "payments",
            label: "Règlements",
        },
        ModuleInfo {
            id: "stock",
            label: "Stock",
        },
        ModuleInfo {
            id: "purchasing",
            label: "Achats",
        },
        ModuleInfo {
            id: "finance",
            label: "Finances",
        },
        ModuleInfo {
            id: "fiscal",
            label: "Fiscalité",
        },
        ModuleInfo {
            id: "reports",
            label: "États",
        },
        ModuleInfo {
            id: "admin",
            label: "Administration",
        },
    ])
}

#[derive(Serialize)]
pub struct ModuleInfo {
    id: &'static str,
    label: &'static str,
}
