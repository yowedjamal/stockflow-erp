use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Single RBAC system — replaces the legacy dual GPU + UTILISATEUR/DROITS model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: Uuid,
    pub login: String,
    pub display_name: String,
    pub role_id: String,        // TEXT ids — "role-supervisor" as well as uuids
    pub agent_id: Option<Uuid>, // seller identity recorded on invoices
    pub is_supervisor: bool,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Role {
    pub id: String,   // TEXT ids — "role-supervisor" as well as uuids
    pub name: String, // was DROITS.libprofil
    pub description: String,
}

/// Application modules — replaces legacy MODULE/HABILLITATION tables.
/// Serialized in permission checks and in the client's navigation tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Module {
    Catalog,    // produits, familles, matières premières
    Tiers,      // clients, fournisseurs, adresses, agents
    Sales,      // devis, commandes, livraisons, factures, avoirs
    Pos,        // caisse / tickets
    Payments,   // règlements, bordereaux, échéanciers, versements
    Stock,      // entrées, sorties, inventaire, journal de stock
    Purchasing, // approvisionnements, commandes fournisseurs
    Finance,    // dépenses, charges, opérations bancaires
    Fiscal,     // MECeF normalization, tax reports
    Reports,    // états & requêtes
    Admin,      // utilisateurs, rôles, paramètres, audit
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    Read,
    Create,
    Update,
    Delete,
    Print,
    Validate, // e.g. normalize an invoice, close a till
    Admin,
}

/// One role's rights on one module (was HABILLITATION row).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModuleGrant {
    pub role_id: String,
    pub module: Module,
    pub permissions: Vec<Permission>,
}

/// Authenticated session handed to clients (password hash never leaves server).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub token: String,
    pub user: User,
    pub grants: Vec<ModuleGrant>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub login: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Company {
    pub id: Uuid,
    pub name: String,
    pub ifu: String, // Benin tax ID, printed on invoices
    pub rccm: String,
    pub address: String,
    pub phone: String,
    pub email: String,
    pub logo_media_id: Option<Uuid>,
}

/// Fiscal year (legacy `Annee` table).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FiscalYear {
    pub id: Uuid,
    pub label: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub is_closed: bool,
}
