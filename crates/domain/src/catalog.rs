use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::fiscal::TaxGroup;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductFamily {
    pub id: Uuid,
    pub code: String, // was Famille.CodeFamille
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Product {
    pub id: Uuid,
    pub reference: String,
    pub name: String,
    pub family_id: Option<Uuid>,
    pub category_id: Option<Uuid>,
    pub photo_media_id: Option<Uuid>, // was Produit.Photo blob
    pub purchase_price: Decimal,
    pub sale_price: Decimal,
    pub tax_group: TaxGroup,          // drives invoice tax breakdown
    pub reorder_level: Decimal,       // was QteReappro
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Category {
    pub id: Uuid,
    pub code: String, // was CATEGORIE.CodeCateg
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawMaterial {
    pub id: Uuid,
    pub name: String,
    pub material_type_id: Option<Uuid>,
    pub purchase_price: Decimal, // was PrixHT
    pub reorder_level: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawMaterialType {
    pub id: Uuid,
    pub name: String,
}
