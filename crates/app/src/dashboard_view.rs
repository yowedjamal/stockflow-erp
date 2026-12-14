//! Home dashboard: key figures, 7-day sales chart, top products, latest
//! invoices and one-click shortcuts. Everything comes from `GET /dashboard`.

use chrono::{Datelike, NaiveDate};
use gpui::{
    div, px, rgb, AsyncApp, Context, Div, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, WeakEntity, Window,
};
use serde_json::Value;

use crate::api::Client;
use crate::ui::{button, c, cell_text, friendly_error, money_dec, status_line, Kind};

#[derive(Clone, Copy)]
pub enum Go {
    NewInvoice,
    NewClient,
    NewProduct,
    NewPO,
    Fiscal,
}

pub struct Shortcut(pub Go);

pub struct DashboardView {
    user: String,
    grants: Vec<best_domain::ModuleGrant>,
    supervisor: bool,
    data: Option<Value>,
    status: String,
}

const DAYS: [&str; 7] = ["lun", "mar", "mer", "jeu", "ven", "sam", "dim"];
const LONG_DAYS: [&str; 7] = [
    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
];
const MONTHS: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];

fn parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

fn compact(v: f64) -> String {
    if v >= 1_000_000.0 {
        format!("{:.1} M", v / 1_000_000.0).replace('.', ",")
    } else if v >= 1_000.0 {
        format!("{:.0} k", v / 1_000.0)
    } else {
        format!("{v:.0}")
    }
}

fn amount(v: f64) -> String {
    money_dec(rust_decimal::Decimal::try_from(v).unwrap_or_default())
}

impl DashboardView {
    pub fn new(
        client: Client,
        user: String,
        grants: Vec<best_domain::ModuleGrant>,
        supervisor: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let view = DashboardView {
            user,
            grants,
            supervisor,
            data: None,
            status: "Chargement…".into(),
        };
        cx.spawn(
            async move |this: WeakEntity<DashboardView>, cx: &mut AsyncApp| {
                let r = client.get("/dashboard").await;
                this.update(cx, |this, cx| {
                    match r {
                        Ok(v) => {
                            this.data = Some(v);
                            this.status = String::new();
                        }
                        Err(e) => this.status = friendly_error(&e),
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
        view
    }

    /// Role-aware gate for the quick actions — a warehouse keeper never sees
    /// "+ Nouvelle facture" (mirrors `AuthUser::require` on the server).
    fn can(&self, module: best_domain::Module, perm: best_domain::Permission) -> bool {
        self.supervisor
            || self
                .grants
                .iter()
                .any(|g| g.module == module && g.permissions.contains(&perm))
    }
}

impl EventEmitter<Shortcut> for DashboardView {}

fn card() -> Div {
    div()
        .p_5()
        .rounded_xl()
        .bg(rgb(c::panel()))
        .border_1()
        .border_color(rgb(c::border()))
        .shadow_sm()
}

fn kpi(label: &str, value: String, sub: String, sub_color: u32, tint: u32) -> Div {
    card()
        .flex_1()
        .min_w(px(170.))
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().w(px(10.)).h(px(10.)).rounded_full().bg(rgb(tint)))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(c::muted()))
                        .child(label.to_string()),
                ),
        )
        .child(div().text_2xl().child(value))
        .child(div().text_sm().text_color(rgb(sub_color)).child(sub))
}

impl Render for DashboardView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(d) = &self.data else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(status_line(&self.status))
                .into_any_element();
        };

        let date = d["date"].as_str().and_then(parse_date);
        let today_txt = date
            .map(|dt| {
                format!(
                    "{} {} {}",
                    LONG_DAYS[dt.weekday().num_days_from_monday() as usize],
                    dt.day(),
                    MONTHS[dt.month0() as usize]
                )
            })
            .unwrap_or_default();

        let mut page = div()
            .id("dash-scroll")
            .size_full()
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_3xl().child(format!("Bonjour, {}", self.user)))
                            .child(div().text_color(rgb(c::muted())).child(format!(
                                "Nous sommes {today_txt}. Voici où en est votre activité."
                            ))),
                    )
                    .child({
                        use best_domain::{Module, Permission};
                        let mut bar = div().flex().gap_2();
                        if self.can(Module::Sales, Permission::Create) {
                            bar = bar.child(
                                button("q-invoice", "+ Nouvelle facture", Kind::Primary).on_click(
                                    cx.listener(|_t, _e, _w, cx| cx.emit(Shortcut(Go::NewInvoice))),
                                ),
                            );
                        }
                        if self.can(Module::Purchasing, Permission::Create) {
                            bar = bar.child(
                                button(
                                    "q-po",
                                    "+ Commande fournisseur",
                                    Kind::Secondary,
                                )
                                .on_click(
                                    cx.listener(|_t, _e, _w, cx| cx.emit(Shortcut(Go::NewPO))),
                                ),
                            );
                        }
                        if self.can(Module::Tiers, Permission::Create) {
                            bar = bar.child(button("q-client", "+ Client", Kind::Secondary).on_click(
                                cx.listener(|_t, _e, _w, cx| cx.emit(Shortcut(Go::NewClient))),
                            ));
                        }
                        if self.can(Module::Catalog, Permission::Create) {
                            bar = bar.child(button("q-product", "+ Produit", Kind::Secondary).on_click(
                                cx.listener(|_t, _e, _w, cx| cx.emit(Shortcut(Go::NewProduct))),
                            ));
                        }
                        bar
                    }),
            );

        let clients = d["counts"]["clients"].as_i64().unwrap_or(0);
        let products = d["counts"]["products"].as_i64().unwrap_or(0);

        if !d["fiscal_enabled"].as_bool().unwrap_or(false) {
            page = page.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .p_4()
                    .rounded_xl()
                    .bg(rgb(c::accent_soft()))
                    .border_1()
                    .border_color(rgb(c::accent()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().child("Vos factures ne sont pas encore certifiées par la DGI"))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(c::muted()))
                                    .child("Activez la facturation légale pour émettre des factures conformes (gratuit)."),
                            ),
                    )
                    .child(
                        button("go-fiscal", "Activer", Kind::Primary).on_click(cx.listener(|_t, _e, _w, cx| cx.emit(Shortcut(Go::Fiscal))),
                        ),
                    ),
            );
        }

        if clients == 0 || products == 0 {
            let step = |done: bool, n: &str, text: &str| {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(28.))
                            .h(px(28.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgb(if done { c::ok() } else { c::accent_dim() }))
                            .text_color(if done {
                                rgb(0xffffff)
                            } else {
                                rgb(c::accent())
                            })
                            .child(if done {
                                "✓".to_string()
                            } else {
                                n.to_string()
                            }),
                    )
                    .child(div().child(text.to_string()))
            };
            page = page.child(
                card()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_xl().child("Pour bien démarrer"))
                    .child(step(
                        products > 0,
                        "1",
                        "Ajoutez vos produits (bouton « + Produit »)",
                    ))
                    .child(step(
                        clients > 0,
                        "2",
                        "Ajoutez vos clients (bouton « + Client »)",
                    ))
                    .child(step(false, "3", "Créez votre première facture")),
            );
        }

        if let Some(s) = d.get("sales").filter(|s| s.is_object()) {
            let f = |k: &str| s[k].as_f64().unwrap_or(0.0);
            let i = |k: &str| s[k].as_i64().unwrap_or(0);
            let (month, prev) = (f("month"), f("prev_month"));
            let (trend, trend_color) = if prev > 0.0 {
                let p = (month - prev) / prev * 100.0;
                (
                    format!(
                        "{} {:+.0} % vs mois dernier",
                        if p >= 0.0 { "▲" } else { "▼" },
                        p
                    ),
                    if p >= 0.0 { c::ok() } else { c::danger() },
                )
            } else {
                ("Premier mois d'activité".to_string(), c::muted())
            };
            let overdue = i("overdue_installments");
            let mut row = div()
                .flex()
                .flex_wrap()
                .gap_4()
                .child(kpi(
                    "Ventes aujourd'hui",
                    format!("{} F", amount(f("today"))),
                    format!("{} facture(s)", i("today_count")),
                    c::muted(),
                    c::accent(),
                ))
                .child(kpi(
                    "Ventes du mois",
                    format!("{} F", amount(month)),
                    trend,
                    trend_color,
                    c::ok(),
                ))
                .child(kpi(
                    "Reste à encaisser",
                    format!("{} F", amount(f("owed"))),
                    {
                        let refund = f("to_refund");
                        let base = if overdue > 0 {
                            format!("{overdue} échéance(s) en retard")
                        } else {
                            format!("{} facture(s) non soldée(s)", i("owed_count"))
                        };
                        if refund > 0.5 {
                            format!("{base} · {} F à rembourser", amount(refund))
                        } else {
                            base
                        }
                    },
                    if overdue > 0 { c::danger() } else { c::muted() },
                    c::warn(),
                ));
            if let Some(st) = d.get("stock").filter(|s| s.is_object()) {
                let n = st["low_count"].as_i64().unwrap_or(0);
                row = row.child(kpi(
                    "Stock à surveiller",
                    n.to_string(),
                    if n == 0 {
                        "Tout est en ordre".to_string()
                    } else {
                        "produit(s) à réapprovisionner".to_string()
                    },
                    if n == 0 { c::ok() } else { c::danger() },
                    c::danger(),
                ));
            }
            page = page.child(row);

            // 7-day bar chart
            let days: Vec<(String, f64)> = s["last_7_days"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|x| {
                            (
                                x["date"].as_str().unwrap_or("").to_string(),
                                x["total"].as_f64().unwrap_or(0.0),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let max = days
                .iter()
                .map(|(_, v)| *v)
                .fold(0.0_f64, f64::max)
                .max(1.0);
            let mut bars = div()
                .flex()
                .items_end()
                .justify_between()
                .gap_3()
                .h(px(190.));
            for (idx, (dt, v)) in days.iter().enumerate() {
                let last = idx + 1 == days.len();
                let label = parse_date(dt)
                    .map(|x| DAYS[x.weekday().num_days_from_monday() as usize])
                    .unwrap_or("");
                let h = (140.0 * v / max).max(4.0) as f32;
                bars = bars.child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_end()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(c::muted()))
                                .child(if *v > 0.0 { compact(*v) } else { String::new() }),
                        )
                        .child(
                            div()
                                .w_full()
                                .max_w(px(56.))
                                .h(px(h))
                                .rounded_t_md()
                                .bg(rgb(if last { c::accent() } else { c::accent_dim() })),
                        )
                        .child(div().text_sm().text_color(rgb(c::muted())).child(label)),
                );
            }
            let chart = card()
                .flex_1()
                .min_w(px(420.))
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_xl().child("Ventes des 7 derniers jours"))
                .child(bars);

            // Top products
            let top = s["top_products"].as_array().cloned().unwrap_or_default();
            let top_max = top
                .iter()
                .filter_map(|t| t["total"].as_str().and_then(|x| x.parse::<f64>().ok()))
                .fold(0.0_f64, f64::max)
                .max(1.0);
            let mut top_col = card()
                .w(px(360.))
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_xl().child("Produits les plus vendus"))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(c::muted()))
                        .child("Ce mois-ci"),
                );
            if top.is_empty() {
                top_col = top_col.child(
                    div()
                        .text_color(rgb(c::muted()))
                        .child("Pas encore de vente ce mois-ci."),
                );
            }
            for t in &top {
                let v = t["total"]
                    .as_str()
                    .and_then(|x| x.parse::<f64>().ok())
                    .unwrap_or(0.0);
                top_col = top_col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .child(div().child(t["label"].as_str().unwrap_or("").to_string()))
                                .child(
                                    div()
                                        .text_color(rgb(c::muted()))
                                        .child(format!("{} F", amount(v))),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(6.))
                                .rounded_full()
                                .bg(rgb(c::secondary()))
                                .child(
                                    div()
                                        .h(px(6.))
                                        .w(px((300.0 * v / top_max).max(6.0) as f32))
                                        .rounded_full()
                                        .bg(rgb(c::accent())),
                                ),
                        ),
                );
            }
            page = page.child(div().flex().flex_wrap().gap_4().child(chart).child(top_col));

            // Recent invoices
            let mut recent = card()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_xl().child("Dernières factures"));
            let rows = s["recent_invoices"].as_array().cloned().unwrap_or_default();
            if rows.is_empty() {
                recent = recent.child(div().text_color(rgb(c::muted())).child(
                    "Aucune facture pour le moment. Créez la première avec « + Nouvelle facture ».",
                ));
            }
            for r in rows {
                let status = r["status"].as_str().unwrap_or("");
                let (badge_bg, badge_fg) = match status {
                    "normalized" => (c::ok(), rgb(0xffffff)),
                    "voided" => (c::danger(), rgb(0xffffff)),
                    _ => (c::secondary(), rgb(c::text())),
                };
                let credit = r["is_credit_note"].as_str() == Some("1");
                recent = recent.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_4()
                        .py_2()
                        .border_b_1()
                        .border_color(rgb(c::border()))
                        .child(div().w(px(150.)).child(format!(
                            "{}{}",
                            r["number"].as_str().unwrap_or(""),
                            if credit { " (avoir)" } else { "" }
                        )))
                        .child(
                            div()
                                .flex_1()
                                .text_color(rgb(c::muted()))
                                .child(r["client"].as_str().unwrap_or("").to_string()),
                        )
                        .child(
                            div()
                                .w(px(110.))
                                .text_color(rgb(c::muted()))
                                .child(cell_text("date", &r["date"])),
                        )
                        .child(
                            div()
                                .w(px(120.))
                                .child(format!("{} F", cell_text("total_ttc", &r["total_ttc"]))),
                        )
                        .child(
                            div()
                                .w(px(110.))
                                .flex()
                                .justify_center()
                                .px_2()
                                .py_1()
                                .rounded_full()
                                .text_sm()
                                .bg(rgb(badge_bg))
                                .text_color(badge_fg)
                                .child(cell_text("status", &r["status"])),
                        ),
                );
            }
            page = page.child(recent);
        }

        // Stock section on its own — without Sales read rights the KPI above
        // never renders, leaving roles like magasinier a blank home page.
        if let Some(st) = d.get("stock").filter(|v| v.is_object()) {
            let n = st["low_count"].as_i64().unwrap_or(0);
            let low = st["low"].as_array().cloned().unwrap_or_default();
            // The KPI already sits inside the sales KPI row when both exist.
            if d.get("sales").is_none() {
                page = page.child(div().flex().flex_wrap().gap_4().child(kpi(
                    "Stock à surveiller",
                    n.to_string(),
                    if n == 0 {
                        "Tout est en ordre".to_string()
                    } else {
                        "produit(s) à réapprovisionner".to_string()
                    },
                    if n == 0 { c::ok() } else { c::danger() },
                    c::danger(),
                )));
            }
            if !low.is_empty() {
                let mut low_card = card()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_xl().child("Produits à réapprovisionner"));
                for p in &low {
                    low_card = low_card.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .py_1()
                            .border_b_1()
                            .border_color(rgb(c::border()))
                            .child(div().child(p["name"].as_str().unwrap_or("").to_string()))
                            .child(
                                div()
                                    .text_color(rgb(c::danger()))
                                    .child(format!(
                                        "{} en stock (seuil {})",
                                        p["physical"].as_str().unwrap_or("0"),
                                        p["reorder_level"].as_str().unwrap_or("0")
                                    )),
                            ),
                    );
                }
                page = page.child(low_card);
            }
        }

        page.child(status_line(&self.status)).into_any_element()
    }
}
