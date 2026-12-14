//! Finances — three tabs: receipts (payments), due installments (overdue in
//! red), and expenses with an inline "Nouvelle dépense" form.

use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled, WeakEntity, Window,
};
use serde_json::{Map, Value};

use crate::api::Client;
use crate::combo::Combo;
use crate::input::TextInput;
use crate::ui::{
    button, c, cell_text, column_label, column_width, friendly_error, status_line, Kind,
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Payments,
    Due,
    Expenses,
}

impl Tab {
    const ALL: [Tab; 3] = [Tab::Payments, Tab::Due, Tab::Expenses];
    fn label(self) -> &'static str {
        match self {
            Tab::Payments => "Encaissements",
            Tab::Due => "Échéances à encaisser",
            Tab::Expenses => "Dépenses",
        }
    }
}

/// Fixed column order per tab — grids show these, never raw field names.
fn cols(tab: Tab) -> &'static [&'static str] {
    match tab {
        Tab::Payments => &[
            "number",
            "date",
            "client_name",
            "invoice_number",
            "mode_name",
            "amount",
        ],
        Tab::Due => &["client_name", "invoice_number", "due_date", "amount"],
        Tab::Expenses => &["date", "label", "charge_name", "amount"],
    }
}

pub struct FinanceView {
    client: Client,
    tab: Tab,
    rows: Vec<Map<String, Value>>,
    status: String,
    // expense form
    exp_label: Entity<TextInput>,
    exp_amount: Entity<TextInput>,
    charge_combo: Entity<Combo>,
    charge_ids: Vec<String>,
    busy: bool,
}

impl FinanceView {
    pub fn new(client: Client, cx: &mut Context<Self>) -> Self {
        let charge_combo = cx.new(|cx| Combo::new("Nature de la dépense…", cx));
        let view = FinanceView {
            client,
            tab: Tab::Payments,
            rows: Vec::new(),
            status: String::new(),
            exp_label: cx.new(|cx| TextInput::new("ex. Loyer du mois", cx)),
            exp_amount: cx.new(|cx| TextInput::new("0", cx).numeric(true)),
            charge_combo,
            charge_ids: Vec::new(),
            busy: false,
        };
        view.load(cx);
        view.load_charges(cx);
        view
    }

    fn path(&self) -> &'static str {
        match self.tab {
            Tab::Payments => "/payments",
            Tab::Due => "/installments/due",
            Tab::Expenses => "/expenses",
        }
    }

    pub fn load(&self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        let path = self.path();
        cx.spawn(
            async move |this: WeakEntity<FinanceView>, cx: &mut AsyncApp| {
                let r = api.get(path).await;
                this.update(cx, |this, cx| {
                    match r {
                        Ok(v) => {
                            let arr = match &v {
                                Value::Array(a) => a.clone(),
                                Value::Object(o) => o
                                    .values()
                                    .find_map(|x| x.as_array().cloned())
                                    .unwrap_or_default(),
                                _ => Vec::new(),
                            };
                            this.rows = arr
                                .into_iter()
                                .filter_map(|x| x.as_object().cloned())
                                .collect();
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
    }

    fn load_charges(&self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        cx.spawn(
            async move |this: WeakEntity<FinanceView>, cx: &mut AsyncApp| {
                if let Ok(v) = api.get("/charge-types").await {
                    this.update(cx, |this, cx| {
                        let arr = v.as_array().cloned().unwrap_or_default();
                        this.charge_ids = arr
                            .iter()
                            .filter_map(|t| t["id"].as_str().map(String::from))
                            .collect();
                        let labels: Vec<String> = arr
                            .iter()
                            .filter_map(|t| t["name"].as_str().map(String::from))
                            .collect();
                        this.charge_combo
                            .update(cx, |c, cx| c.set_items(labels, cx));
                        cx.notify();
                    })
                    .ok();
                }
            },
        )
        .detach();
    }

    fn save_expense(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let label = self.exp_label.read(cx).text.trim().to_string();
        let amount: f64 = self
            .exp_amount
            .read(cx)
            .text
            .trim()
            .replace(',', ".")
            .parse()
            .unwrap_or_default();
        if label.is_empty() {
            self.status = "⚠ Indiquez la nature de la dépense (ex. Loyer du mois).".into();
            cx.notify();
            return;
        }
        if amount <= 0.0 {
            self.status = "⚠ Indiquez un montant supérieur à 0.".into();
            cx.notify();
            return;
        }
        let charge_type_id = self
            .charge_combo
            .read(cx)
            .selected()
            .and_then(|i| self.charge_ids.get(i).cloned());
        self.busy = true;
        self.status = "Enregistrement…".into();
        cx.notify();
        let api = self.client.clone();
        let date = chrono::Utc::now().format("%Y-%m-%d").to_string();
        cx.spawn(
            async move |this: WeakEntity<FinanceView>, cx: &mut AsyncApp| {
                let r = api
                    .post(
                        "/expenses",
                        serde_json::json!({
                            "date": date, "label": label,
                            "amount": amount, "charge_type_id": charge_type_id,
                        }),
                    )
                    .await;
                this.update(cx, |this, cx| {
                    this.busy = false;
                    match r {
                        Ok(_) => {
                            this.status = "✓ Dépense enregistrée.".into();
                            this.exp_label.update(cx, |i, cx| i.set_text("", cx));
                            this.exp_amount.update(cx, |i, cx| i.set_text("", cx));
                            this.load(cx);
                        }
                        Err(e) => this.status = friendly_error(&e),
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn grid(&self, _cx: &Context<Self>) -> gpui::Div {
        let ks = cols(self.tab);
        let today = chrono::Utc::now().format("%Y-%m-%d").to_string();

        let mut head = div().flex().bg(rgb(c::head())).px_3().py_2();
        for k in ks {
            head = head.child(
                div()
                    .w(px(column_width(k)))
                    .pr_3()
                    .overflow_hidden()
                    .text_sm()
                    .text_color(rgb(c::muted()))
                    .child(column_label(k)),
            );
        }

        let mut body = div()
            .flex()
            .flex_col()
            .id("fin-grid")
            .overflow_y_scroll()
            .flex_1()
            .min_h(px(0.));
        if self.rows.is_empty() {
            body = body.child(
                div().p_4().text_color(rgb(c::muted())).child(
                    match self.tab {
                        Tab::Payments => "Aucun encaissement pour le moment. Les règlements enregistrés sur les factures apparaîtront ici.",
                        Tab::Due => "Aucune échéance en retard. Bonne nouvelle !",
                        Tab::Expenses => "Aucune dépense enregistrée.",
                    },
                ),
            );
        }
        for (i, row) in self.rows.iter().enumerate() {
            let mut line = div().flex().px_3().py_2().bg(rgb(if i % 2 == 0 {
                c::row_a()
            } else {
                c::row_b()
            }));
            let overdue = self.tab == Tab::Due
                && row
                    .get("due_date")
                    .and_then(|v| v.as_str())
                    .is_some_and(|d| d < today.as_str());
            for k in ks {
                let v = row.get(*k).unwrap_or(&Value::Null);
                let mut cell = div().w(px(column_width(k))).overflow_hidden();
                if overdue && *k == "due_date" {
                    cell = cell.text_color(rgb(c::danger()));
                }
                line = line.child(cell.child(cell_text(k, v)));
            }
            if overdue {
                line = line.child(
                    div()
                        .text_sm()
                        .text_color(rgb(c::danger()))
                        .child("En retard"),
                );
            }
            body = body.child(line);
        }

        let total_w: f32 = ks.iter().map(|k| column_width(k)).sum();
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(rgb(c::border()))
            .child(
                div()
                    .id("fin-x")
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_x_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .h_full()
                            .w(px(total_w))
                            .child(head)
                            .child(body),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .py_1()
                    .text_sm()
                    .text_color(rgb(c::muted()))
                    .child(format!("{} élément(s)", self.rows.len())),
            )
    }
}

impl Render for FinanceView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut tabs = div().flex().gap_2().items_center().flex_wrap();
        for (i, t) in Tab::ALL.iter().enumerate() {
            let active = *t == self.tab;
            tabs = tabs.child(
                button(
                    ("ftab", i),
                    t.label(),
                    if active {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _e, _w, cx| {
                        this.tab = *t;
                        this.status = String::new();
                        this.load(cx);
                        cx.notify();
                    }),
                ),
            );
        }
        tabs = tabs.child(
            button("fin-refresh", "Actualiser", Kind::Secondary).on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _e, _w, cx| this.load(cx)),
            ),
        );

        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(tabs)
            .child(self.grid(cx))
            .child(status_line(&self.status));

        if self.tab == Tab::Expenses {
            root = root.child(
                div()
                    .flex()
                    .gap_3()
                    .items_end()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(c::panel()))
                    .border_1()
                    .border_color(rgb(c::border()))
                    .child(div().flex_1().min_w(px(220.)).child(crate::ui::field(
                        "Nouvelle dépense",
                        None,
                        self.exp_label.clone(),
                    )))
                    .child(div().w(px(160.)).child(crate::ui::field(
                        "Montant (FCFA)",
                        None,
                        self.exp_amount.clone(),
                    )))
                    .child(
                        div()
                            .w(px(220.))
                            .flex_shrink_0()
                            .child(self.charge_combo.clone()),
                    )
                    .child(
                        button(
                            "exp-save",
                            if self.busy {
                                "Enregistrement…"
                            } else {
                                "Enregistrer la dépense"
                            },
                            Kind::Primary,
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| this.save_expense(cx)),
                        ),
                    ),
            );
        }
        root
    }
}
