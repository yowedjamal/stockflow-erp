use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Client type drives the fiscal regime / invoice template
/// (legacy TYPE_CLIENT: private vs public sector customers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientKind {
    Private,
    Public,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Client {
    pub id: Uuid,
    pub number: String, // was NumClient
    pub kind: ClientKind,
    pub civility: Option<String>,
    pub name: String,
    pub ifu: Option<String>, // customer tax ID printed on normalized invoices
    pub phone: Option<String>,
    pub email: Option<String>,
    pub city_id: Option<Uuid>,
    pub credit_limit: Option<rust_decimal::Decimal>,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Address {
    pub id: Uuid,
    pub client_id: Uuid,
    pub kind: AddressKind, // billing (Adr_Facturation) or shipping (Adr_Livraison)
    pub label: Option<String>,
    pub line1: String,
    pub city: Option<String>,
    pub country: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddressKind {
    Billing,
    Shipping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Supplier {
    pub id: Uuid,
    pub number: String, // was NumFournisseur
    pub name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct City {
    pub id: Uuid,
    pub name: String,
    pub country: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryMode {
    pub id: Uuid,
    pub name: String, // was ModeLivraison.LibModeLivraison
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Destination {
    pub id: Uuid,
    pub name: String,
    pub address: Option<String>,
}

/// Employee (seller) — was Agent + FONCTION_AGENT.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    pub id: Uuid,
    pub number: String, // was NumAgent
    pub first_name: String,
    pub last_name: String,
    pub function_id: Option<Uuid>,
    pub address: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentFunction {
    pub id: Uuid,
    pub name: String,
}
