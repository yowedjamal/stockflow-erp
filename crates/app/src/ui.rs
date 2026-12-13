//! Shared look & feel + plain-French helpers. Every screen builds on these so
//! the app stays consistent: big targets, high contrast, no technical jargon.

use gpui::{
    div, px, rgb, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Stateful, Styled,
};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde_json::Value;

pub mod c {
    pub const BG: u32 = 0x0f141a;
    pub const PANEL: u32 = 0x161d26;
    pub const ROW_A: u32 = 0x141a22;
    pub const ROW_B: u32 = 0x10151c;
    pub const HEAD: u32 = 0x1f2833;
    pub const FIELD: u32 = 0x1c2128;
    pub const BORDER: u32 = 0x3a424c;
    pub const TEXT: u32 = 0xf0f3f6;
    pub const MUTED: u32 = 0x9aa4af;
    pub const ACCENT: u32 = 0x2f81f7;
    pub const ACCENT_DIM: u32 = 0x1f4f99;
    pub const OK: u32 = 0x3fb950;
    pub const DANGER: u32 = 0xf85149;
    pub const DANGER_BG: u32 = 0x7a2220;
    pub const SECONDARY: u32 = 0x30363d;
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Secondary,
    Danger,
}

/// Big, obvious button (min 40px tall). Caller adds `.on_mouse_down(..)`.
pub fn button(id: impl Into<ElementId>, label: impl IntoElement, kind: Kind) -> Stateful<Div> {
    let bg = match kind {
        Kind::Primary => c::ACCENT,
        Kind::Secondary => c::SECONDARY,
        Kind::Danger => c::DANGER_BG,
    };
    div()
        .id(id)
        .min_h(px(40.))
        .px_4()
        .py_2()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .bg(rgb(bg))
        .text_color(rgb(c::TEXT))
        .cursor_pointer()
        .hover(|s| s.opacity(0.85))
        .child(label)
}

/// Label above a field + optional help line under it.
pub fn field(label: &str, hint: Option<&str>, input: impl IntoElement) -> Div {
    let mut d = div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_sm()
                .text_color(rgb(c::TEXT))
                .child(label.to_string()),
        )
        .child(input);
    if let Some(h) = hint {
        d = d.child(
            div()
                .text_xs()
                .text_color(rgb(c::MUTED))
                .child(h.to_string()),
        );
    }
    d
}

pub fn title(text: &str, sub: Option<&str>) -> Div {
    let mut d = div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_2xl().child(text.to_string()));
    if let Some(s) = sub {
        d = d.child(div().text_color(rgb(c::MUTED)).child(s.to_string()));
    }
    d
}

/// Status line: red for "⚠", green for "✓", muted otherwise.
pub fn status_line(text: &str) -> Div {
    let col = if text.starts_with('⚠') {
        c::DANGER
    } else if text.starts_with('✓') {
        c::OK
    } else {
        c::MUTED
    };
    div().text_color(rgb(col)).child(text.to_string())
}

pub fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .bg(rgb(c::PANEL))
        .border_1()
        .border_color(rgb(c::BORDER))
}

fn group(n: i128) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(ch);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// "12500.0000" → "12 500". FCFA has no decimals.
pub fn money_dec(d: Decimal) -> String {
    group(d.round().to_i128().unwrap_or(0))
}

pub fn money(s: &str) -> String {
    s.parse::<Decimal>()
        .map(money_dec)
        .unwrap_or_else(|_| s.to_string())
}

pub fn fcfa(d: Decimal) -> String {
    format!("{} FCFA", money_dec(d))
}

pub fn tax_label(g: best_domain::TaxGroup) -> &'static str {
    match format!("{g:?}").as_str() {
        "A" => "A · Exonéré",
        "B" => "B · TVA 18 %",
        "C" => "C · Exportation",
        "D" => "D · Conventionnel",
        "E" => "E · Régime TPS",
        _ => "Autre",
    }
}

/// Turns technical errors into one clear sentence the user can act on.
pub fn friendly_error(e: &anyhow::Error) -> String {
    let s = e.to_string();
    let l = s.to_lowercase();
    let msg = if l.contains("error sending request")
        || l.contains("connection refused")
        || l.contains("tcp connect")
        || l.contains("error trying to connect")
    {
        "Impossible de joindre le serveur. Vérifiez qu'il est démarré, puis réessayez.".to_string()
    } else if l.contains("identifiants invalides") {
        "Identifiant ou mot de passe incorrect.".into()
    } else if l.starts_with("401") {
        "Votre session a expiré. Reconnectez-vous.".into()
    } else if l.starts_with("403") {
        "Vous n'avez pas le droit de faire cette action.".into()
    } else if l.starts_with("404") {
        "Élément introuvable.".into()
    } else if l.starts_with("409") {
        "Cet élément existe déjà.".into()
    } else if l.starts_with("500") || l.starts_with("502") || l.starts_with("503") {
        "Le serveur a rencontré un problème. Réessayez ; si cela continue, contactez l'assistance."
            .into()
    } else if let Some((_, body)) = s.split_once(": ") {
        body.trim().to_string()
    } else {
        s
    };
    format!("⚠ {msg}")
}

// ---------- generic data grid helpers (French labels, no raw keys) ----------

pub fn column_label(key: &str) -> String {
    let known = match key {
        "number" => "N°",
        "reference" => "Référence",
        "name" => "Nom",
        "label" => "Libellé",
        "kind" => "Type",
        "ifu" => "IFU",
        "phone" => "Téléphone",
        "email" => "Email",
        "address" => "Adresse",
        "sale_price" => "Prix de vente",
        "purchase_price" => "Prix d'achat",
        "tax_group" => "Taxe",
        "status" => "Statut",
        "date" => "Date",
        "due_date" => "Échéance",
        "total_ht" => "Total HT",
        "total_vat" => "TVA",
        "total_ttc" => "Total TTC",
        "aib" => "AIB",
        "net_a_payer" => "Net à payer",
        "amount" => "Montant",
        "balance" => "Solde",
        "client_name" => "Client",
        "quantity" => "Quantité",
        "stock" => "Stock",
        "opened_at" => "Ouverture",
        "closed_at" => "Clôture",
        "opening_float" => "Fond de caisse",
        "cashier" => "Caissier",
        "created_at" => "Créé le",
        "is_active" => "Actif",
        "city" => "Ville",
        "paid" => "Payé",
        "remaining" => "Reste à payer",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    let t = key.replace('_', " ");
    let mut ch = t.chars();
    ch.next()
        .map(|f| f.to_uppercase().collect::<String>() + ch.as_str())
        .unwrap_or_default()
}

pub fn column_hidden(key: &str) -> bool {
    key == "id"
        || key.ends_with("_id")
        || key.contains("password")
        || key.contains("token")
        || key.contains("hash")
        || key.contains("payload")
}

pub fn column_rank(key: &str) -> usize {
    const ORDER: [&str; 12] = [
        "number",
        "reference",
        "date",
        "name",
        "label",
        "client_name",
        "kind",
        "status",
        "total_ttc",
        "net_a_payer",
        "sale_price",
        "balance",
    ];
    ORDER.iter().position(|k| *k == key).unwrap_or(ORDER.len())
}

pub fn is_money(key: &str) -> bool {
    [
        "price",
        "total",
        "amount",
        "balance",
        "aib",
        "vat",
        "net_",
        "float",
        "paid",
        "remaining",
    ]
    .iter()
    .any(|k| key.contains(k))
}

pub fn column_width(key: &str) -> f32 {
    match key {
        "name" | "label" | "client_name" | "address" | "email" => 240.,
        "number" | "reference" | "ifu" | "phone" => 150.,
        _ if is_money(key) => 140.,
        _ => 130.,
    }
}

fn status_fr(s: &str) -> Option<&'static str> {
    Some(match s {
        "draft" => "Brouillon",
        "normalized" => "Certifiée",
        "voided" => "Annulée",
        "open" => "Ouverte",
        "closed" => "Fermée",
        "paid" => "Payée",
        "pending" => "En attente",
        "confirmed" => "Confirmé",
        "private" => "Privé",
        "public" => "Public",
        "supplier" => "Fournisseur",
        _ => return None,
    })
}

pub fn cell_text(key: &str, v: &Value) -> String {
    match v {
        Value::Null => "—".into(),
        Value::Bool(b) => if *b { "Oui" } else { "Non" }.into(),
        Value::Number(n) if is_money(key) => money(&n.to_string()),
        Value::Number(n) => n.to_string(),
        Value::String(s) if s.is_empty() => "—".into(),
        Value::String(s) if key == "tax_group" => s
            .chars()
            .next()
            .map(|ch| match ch {
                'A' => "A · Exonéré",
                'B' => "B · TVA 18 %",
                'C' => "C · Exportation",
                'D' => "D · Conventionnel",
                'E' => "E · Régime TPS",
                _ => "Autre",
            })
            .unwrap_or("—")
            .to_string(),
        Value::String(s) if is_money(key) && s.parse::<Decimal>().is_ok() => money(s),
        Value::String(s) => {
            let b = s.as_bytes();
            if s.len() >= 10
                && b[4] == b'-'
                && b[7] == b'-'
                && b[..4].iter().all(u8::is_ascii_digit)
            {
                format!("{}/{}/{}", &s[8..10], &s[5..7], &s[..4])
            } else {
                status_fr(s)
                    .map(str::to_string)
                    .unwrap_or_else(|| s.clone())
            }
        }
        other => other.to_string(),
    }
}
