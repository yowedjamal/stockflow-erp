use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// MECeF tax group (Benin DGI "groupe d'imposition" printed on invoices).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaxGroup {
    A, // exempt
    B, // 18% standard
    C,
    D,
    E,
}

impl TaxGroup {
    /// VAT rate for the group. Evidence: printed invoice shows group B at 18%.
    pub fn vat_rate(self) -> Decimal {
        match self {
            TaxGroup::B => Decimal::new(18, 0),
            _ => Decimal::ZERO,
        }
    }
}

/// AIB — Acompte sur l'Impôt sur les Bénéfices. Evidence: "AIB (1 %)" line.
pub const AIB_RATE: i64 = 1;

/// Per-line computation, mirroring invoice columns Qté/PU/Remise/TVA/Montant TTC.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineTax {
    pub tax_group: TaxGroup,
    pub quantity: Decimal,
    pub unit_price: Decimal, // HT
    pub discount: Decimal,   // line discount amount
    pub net_ht: Decimal,
    pub vat: Decimal,
    pub total_ttc: Decimal,
}

/// Aggregate for one tax group (the "Groupe d'imposition" table on prints).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxGroupTotal {
    pub group: TaxGroup,
    pub amount_ht: Decimal,
    pub vat_rate: Decimal,
    pub vat_amount: Decimal,
}

/// Invoice totals — the feature at the heart of the legacy app.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvoiceTotals {
    pub total_ht: Decimal,
    pub total_vat: Decimal,
    pub total_ttc: Decimal,
    pub aib: Decimal,
    pub net_a_payer: Decimal, // NAP = TTC + AIB (evidence: sample invoice 645 + 5 = 650)
    pub groups: Vec<TaxGroupTotal>,
    pub article_count: u32,
}

pub fn compute_line_tax(
    tax_group: TaxGroup,
    quantity: Decimal,
    unit_price: Decimal,
    discount: Decimal,
) -> LineTax {
    let net_ht = (quantity * unit_price - discount).max(Decimal::ZERO);
    let vat = net_ht * tax_group.vat_rate() / Decimal::new(100, 0);
    LineTax {
        tax_group,
        quantity,
        unit_price,
        discount,
        net_ht,
        vat,
        total_ttc: net_ht + vat,
    }
}

pub fn compute_invoice_totals(lines: &[LineTax], aib_applies: bool) -> InvoiceTotals {
    let mut groups: Vec<TaxGroupTotal> = Vec::new();
    for l in lines {
        match groups.iter_mut().find(|g| g.group == l.tax_group) {
            Some(g) => {
                g.amount_ht += l.net_ht;
                g.vat_amount += l.vat;
            }
            None => groups.push(TaxGroupTotal {
                group: l.tax_group,
                amount_ht: l.net_ht,
                vat_rate: l.tax_group.vat_rate(),
                vat_amount: l.vat,
            }),
        }
    }
    let total_ht = lines.iter().map(|l| l.net_ht).sum::<Decimal>();
    let total_vat = lines.iter().map(|l| l.vat).sum::<Decimal>();
    let total_ttc = lines.iter().map(|l| l.total_ttc).sum::<Decimal>();
    let aib = if aib_applies {
        total_ht * Decimal::new(AIB_RATE, 0) / Decimal::new(100, 0)
    } else {
        Decimal::ZERO
    };
    InvoiceTotals {
        total_ht,
        total_vat,
        total_ttc,
        aib,
        net_a_payer: total_ttc + aib,
        groups,
        article_count: lines.len() as u32,
    }
}

/// Certification journal — modern equivalent of the legacy `WDMECeF` table
/// (DateRequest / JSONRequest / DateRespons), made immutable and linked to
/// the invoice it certifies.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FiscalCertification {
    pub id: Uuid,
    pub invoice_id: Uuid,
    pub requested_at: DateTime<Utc>,
    pub request_payload: serde_json::Value,
    pub responded_at: Option<DateTime<Utc>>,
    pub response_payload: Option<serde_json::Value>,
    pub status: CertificationStatus,
    /// Security elements returned by the authority (QR/SECeF data, NIM…).
    pub certificate_ref: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CertificationStatus {
    Pending,
    Certified,
    Rejected,
    Failed,
}

/// MECeF activation parameters — modern `ParametreMCF`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FiscalSettings {
    pub enabled: bool,                         // was Acti
    pub auto_normalize: bool,                  // was NormaliseAuto
    pub first_date: Option<chrono::NaiveDate>, // was FirstDate
    pub endpoint_url: Option<String>,
}
