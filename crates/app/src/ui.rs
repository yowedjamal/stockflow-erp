//! Shared look & feel + plain-French helpers. Every screen builds on these so
//! the app stays consistent: big targets, high contrast, no technical jargon.

use gpui::{
    div, px, rgb, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Stateful, Styled,
};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde_json::Value;

/// Theme palette. Colors are functions so the whole UI follows the light/dark
/// switch; the choice is saved per Windows user.
pub mod c {
    use std::sync::atomic::{AtomicBool, Ordering};

    static DARK: AtomicBool = AtomicBool::new(false);

    pub fn is_dark() -> bool {
        DARK.load(Ordering::Relaxed)
    }

    fn pref_path() -> Option<std::path::PathBuf> {
        let base = std::env::var_os("APPDATA")?;
        Some(
            std::path::Path::new(&base)
                .join("stockflow")
                .join("theme.txt"),
        )
    }

    pub fn load_pref() {
        if let Some(p) = pref_path() {
            if let Ok(s) = std::fs::read_to_string(p) {
                DARK.store(s.trim() == "dark", Ordering::Relaxed);
            }
        }
    }

    pub fn toggle() {
        let d = !is_dark();
        DARK.store(d, Ordering::Relaxed);
        if let Some(p) = pref_path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(p, if d { "dark" } else { "light" });
        }
    }

    macro_rules! palette {
        ($($name:ident: $light:expr, $dark:expr;)*) => {
            $(pub fn $name() -> u32 { if is_dark() { $dark } else { $light } })*
        };
    }

    palette! {
        bg:          0xf3f5fa, 0x0b1220;
        panel:       0xffffff, 0x111a2b;
        row_a:       0xffffff, 0x0f1828;
        row_b:       0xf6f8fc, 0x0c1422;
        head:        0xe8edf7, 0x16223a;
        field:       0xffffff, 0x0f1a2e;
        border:      0xd3dbea, 0x24324d;
        text:        0x0f172a, 0xe8eefc;
        muted:       0x5b6b86, 0x8fa0bf;
        accent:      0x2563eb, 0x3b82f6;
        accent_dim:  0xdbe6ff, 0x1e3a6e;
        accent_soft: 0xeaf1ff, 0x14264a;
        sidebar:     0x0f2557, 0x080d19;
        sidebar_hover: 0x1c3a85, 0x14203a;
        ok:          0x059669, 0x34d399;
        danger:      0xdc2626, 0xf87171;
        danger_bg:   0xdc2626, 0x991b1b;
        secondary:   0xe4e9f4, 0x1b2740;
        warn:        0xd97706, 0xfbbf24;
    }
}

/// Keep gpui-component's theme in sync with our light/dark palette —
/// call after load_pref() and after each toggle.
pub fn sync_lib_theme(cx: &mut gpui::App) {
    gpui_component::Theme::global_mut(cx).mode = if c::is_dark() {
        gpui_component::ThemeMode::Dark
    } else {
        gpui_component::ThemeMode::Light
    };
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
        Kind::Primary => c::accent(),
        Kind::Secondary => c::panel(),
        Kind::Danger => c::danger_bg(),
    };
    let mut d = div()
        .id(id)
        .min_h(px(40.))
        .px_4()
        .py_2()
        .flex()
        .items_center()
        .justify_center()
        .rounded_lg()
        .bg(rgb(bg))
        .text_color(if kind == Kind::Secondary {
            rgb(c::text())
        } else {
            rgb(0xffffff)
        })
        .cursor_pointer();
    if kind == Kind::Secondary {
        d = d.border_1().border_color(rgb(c::border()));
    } else {
        d = d.shadow_xs();
    }
    d.hover(|s| s.opacity(0.88)).child(label)
}

/// Standard page header — title + subtitle on the left, actions on the right.
/// Same layout on every screen so buttons always live in the same place.
pub fn header(text: &str, sub: Option<&str>, actions: Vec<gpui::AnyElement>) -> Div {
    let mut d = div()
        .flex()
        .items_end()
        .justify_between()
        .gap_4()
        .flex_wrap()
        .child(title(text, sub));
    if !actions.is_empty() {
        d = d.child(
            div()
                .flex()
                .gap_3()
                .flex_wrap()
                .items_center()
                .children(actions),
        );
    }
    d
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
                .text_color(rgb(c::text()))
                .child(label.to_string()),
        )
        .child(input);
    if let Some(h) = hint {
        d = d.child(
            div()
                .text_xs()
                .text_color(rgb(c::muted()))
                .child(h.to_string()),
        );
    }
    d
}

pub fn title(text: &str, sub: Option<&str>) -> Div {
    let mut d = div().flex().flex_col().gap_1().child(
        div()
            .text_2xl()
            .font_weight(gpui::FontWeight::BOLD)
            .child(text.to_string()),
    );
    if let Some(s) = sub {
        d = d.child(div().text_color(rgb(c::muted())).child(s.to_string()));
    }
    d
}

/// Status line: red for "⚠", green for "✓", muted otherwise.
pub fn status_line(text: &str) -> Div {
    let col = if text.starts_with('⚠') {
        c::danger()
    } else if text.starts_with('✓') {
        c::ok()
    } else {
        c::muted()
    };
    div().text_color(rgb(col)).child(text.to_string())
}

pub fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_5()
        .rounded_xl()
        .bg(rgb(c::panel()))
        .border_1()
        .border_color(rgb(c::border()))
        .shadow_sm()
}

/// Small colored pill for statuses ("Actif", "Certifiée"…).
pub fn badge(text: &str, tone: Kind) -> Div {
    let (bg, fg) = match tone {
        Kind::Primary => (c::accent_dim(), c::accent()),
        Kind::Secondary => (c::secondary(), c::muted()),
        Kind::Danger => (0xfee2e2, 0xb91c1c),
    };
    div()
        .px_3()
        .py_1()
        .rounded_full()
        .bg(rgb(bg))
        .text_sm()
        .text_color(rgb(fg))
        .child(text.to_string())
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
        "supplier_name" => "Fournisseur",
        "invoice_number" => "Facture",
        "mode_name" => "Moyen de paiement",
        "charge_name" => "Nature",
        "role_name" => "Rôle",
        "login" => "Identifiant",
        "display_name" => "Nom affiché",
        "unit_cost" => "Prix d'achat",
        "paid_at" => "Payée le",
        "total" => "Total",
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
    const ORDER: [&str; 16] = [
        "number",
        "reference",
        "date",
        "due_date",
        "name",
        "label",
        "client_name",
        "supplier_name",
        "invoice_number",
        "kind",
        "status",
        "mode_name",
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
        "mode_name" | "charge_name" | "role_name" | "display_name" => 170.,
        _ if is_money(key) => 140.,
        _ => 130.,
    }
}

/// Text columns that stretch to fill free space instead of fixed px.
pub fn column_flex(key: &str) -> bool {
    matches!(
        key,
        "name"
            | "label"
            | "client_name"
            | "supplier_name"
            | "address"
            | "email"
            | "charge_name"
            | "display_name"
    )
}

/// Sized cell for one grid column: text columns flex, others keep fixed width.
/// Money columns right-align. Caller adds `.child(cell_text(..))`.
pub fn grid_col(key: &str) -> Div {
    let d = div().pr_3().overflow_hidden();
    let d = if column_flex(key) {
        d.flex_1().min_w(px(140.))
    } else {
        d.w(px(column_width(key)))
    };
    if is_money(key) {
        d.flex().justify_end().text_right()
    } else {
        d
    }
}

fn status_fr(s: &str) -> Option<&'static str> {
    Some(match s {
        "draft" => "Brouillon",
        "normalized" => "Certifiée",
        "voided" => "Annulée",
        "cancelled" => "Annulée",
        "open" => "Ouverte",
        "closed" => "Fermée",
        "paid" => "Payée",
        "partially_paid" => "Partiellement payée",
        "received" => "Réceptionnée",
        "delivered" => "Livrée",
        "invoiced" => "Facturée",
        "pending" => "En attente",
        "confirmed" => "Confirmée",
        "done" => "Réussi",
        "failed" => "Échec",
        "running" => "En cours",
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
