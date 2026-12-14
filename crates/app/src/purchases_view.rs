//! Achats — supplier purchase orders and goods receipts. Row click → detail
//! and lifecycle actions (receive → posts stock in, cancel). Create buttons
//! live in the shell toolbar (editor + supplier form).

use gpui::{
    div, px, rgb, AsyncApp, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
};
use serde_json::{Map, Value};

use crate::api::Client;
use crate::ui::{
    button, c, cell_text, column_hidden, column_label, column_rank, friendly_error, status_line,
    Kind,
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Orders,
    Receipts,
}

impl Tab {
    const ALL: [Tab; 2] = [Tab::Orders, Tab::Receipts];
    fn label(self) -> &'static str {
        match self {
            Tab::Orders => "Commandes fournisseurs",
            Tab::Receipts => "Réceptions (entrées en stock)",
        }
    }
    fn path(self) -> &'static str {
        match self {
            Tab::Orders => "/purchase-orders",
            Tab::Receipts => "/goods-receipts",
        }
    }
}

pub struct PurchasesView {
    client: Client,
    tab: Tab,
    rows: Vec<Map<String, Value>>,
    detail: Option<(String, Value)>,
    detail_lines: Vec<Map<String, Value>>,
    confirm_cancel: bool,
    status: String,
}

impl PurchasesView {
    pub fn new(client: Client, cx: &mut Context<Self>) -> Self {
        let view = PurchasesView {
            client,
            tab: Tab::Orders,
            rows: Vec::new(),
            detail: None,
            detail_lines: Vec::new(),
            confirm_cancel: false,
            status: String::new(),
        };
        view.load(cx);
        view
    }

    pub fn load(&self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        let path = self.tab.path();
        cx.spawn(
            async move |this: WeakEntity<PurchasesView>, cx: &mut AsyncApp| {
                let r = api.get(path).await;
                this.update(cx, |this, cx| {
                    match r {
                        Ok(v) => {
                            this.rows = v
                                .as_array()
                                .cloned()
                                .unwrap_or_default()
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

    fn open(&mut self, id: String, cx: &mut Context<Self>) {
        if self.tab == Tab::Receipts {
            return; // receipts have no actions — nothing to open
        }
        let api = self.client.clone();
        let path = format!("/purchase-orders/{id}");
        cx.spawn(
            async move |this: WeakEntity<PurchasesView>, cx: &mut AsyncApp| {
                let r = api.get(&path).await;
                this.update(cx, |this, cx| {
                    if let Ok(v) = r {
                        this.detail_lines = v["lines"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default()
                            .into_iter()
                            .filter_map(|x| x.as_object().cloned())
                            .collect();
                        this.detail = Some((id, v["order"].clone()));
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn act(&mut self, action: &'static str, cx: &mut Context<Self>) {
        let Some((id, _)) = &self.detail else { return };
        if action == "cancel" && !self.confirm_cancel {
            self.confirm_cancel = true;
            self.status =
                "⚠ Cliquez sur « Oui, annuler » pour confirmer l'annulation de la commande.".into();
            cx.notify();
            return;
        }
        self.confirm_cancel = false;
        let api = self.client.clone();
        let path = format!("/purchase-orders/{id}/{action}");
        cx.spawn(
            async move |this: WeakEntity<PurchasesView>, cx: &mut AsyncApp| {
                let r = api.post(&path, serde_json::json!({})).await;
                this.update(cx, |this, cx| {
                    match r {
                        Ok(v) => {
                            let num = v["number"].as_str().unwrap_or("");
                            this.status = if action == "receive" {
                                format!("✓ Marchandise entrée en stock (bon {num})")
                            } else {
                                "✓ Fait.".into()
                            };
                            this.detail = None;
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
}

impl Render for PurchasesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut tabs = div().flex().gap_2().flex_wrap();
        for (i, t) in Tab::ALL.iter().enumerate() {
            let active = *t == self.tab;
            tabs = tabs.child(
                button(
                    ("ptab", i),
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
                        this.detail = None;
                        this.confirm_cancel = false;
                        this.status = String::new();
                        this.load(cx);
                        cx.notify();
                    }),
                ),
            );
        }

        let mut list = div()
            .flex()
            .flex_col()
            .id("po-list")
            .overflow_y_scroll()
            .w(px(520.))
            .gap_1();
        if self.rows.is_empty() && self.status.is_empty() {
            list = list.child(
                div()
                    .p_4()
                    .text_color(rgb(c::muted()))
                    .child("Rien ici pour le moment. Cliquez sur « + Commande fournisseur » ci-dessus pour commencer."),
            );
        }
        for (i, row) in self.rows.iter().enumerate() {
            let num = row
                .get("number")
                .and_then(|v| v.as_str())
                .unwrap_or("?")
                .to_string();
            let who = row
                .get("supplier_name")
                .and_then(|v| v.as_str())
                .unwrap_or("—")
                .to_string();
            let date = row
                .get("date")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let st = row
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let total = row
                .get("total")
                .map(|v| cell_text("total_price", v))
                .unwrap_or_default();
            let id = row
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            list = list.child(
                div()
                    .id(SharedString::from(format!("po-{i}")))
                    .p_2()
                    .rounded_md()
                    .bg(if i % 2 == 0 {
                        rgb(c::row_a())
                    } else {
                        rgb(c::row_b())
                    })
                    .cursor_pointer()
                    .flex()
                    .gap_3()
                    .child(div().w(px(110.)).child(num))
                    .child(div().w(px(150.)).overflow_hidden().child(who))
                    .child(
                        div()
                            .w(px(90.))
                            .child(cell_text("date", &Value::String(date))),
                    )
                    .child(
                        div()
                            .w(px(90.))
                            .text_color(rgb(c::muted()))
                            .child(cell_text("status", &Value::String(st))),
                    )
                    .child(div().flex_1().child(total))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            this.open(id.clone(), cx);
                        }),
                    ),
            );
        }

        let mut detail_pane = div()
            .id("po-detail-scroll")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3();
        if let Some((_, doc)) = &self.detail {
            let mut fields = div().flex().flex_col().gap_1();
            let mut entries: Vec<(String, Value)> = doc
                .as_object()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .collect();
            entries.sort_by_key(|(k, _)| column_rank(k));
            for (k, v) in entries {
                if column_hidden(&k) {
                    continue;
                }
                fields = fields.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .w(px(150.))
                                .text_color(rgb(c::muted()))
                                .child(column_label(&k)),
                        )
                        .child(div().child(cell_text(&k, &v))),
                );
            }
            detail_pane = detail_pane.child(fields);
            for l in &self.detail_lines {
                let line = format!(
                    "{} × {}  ·  {} FCFA",
                    l.get("quantity")
                        .map(|v| cell_text("quantity", v))
                        .unwrap_or_default(),
                    l.get("label").and_then(|v| v.as_str()).unwrap_or(""),
                    l.get("unit_cost")
                        .map(|v| cell_text("unit_cost_price", v))
                        .unwrap_or_default(),
                );
                detail_pane = detail_pane.child(div().text_color(rgb(c::muted())).child(line));
            }
            let st = doc["status"].as_str().unwrap_or_default();
            if st == "open" {
                detail_pane = detail_pane.child(
                    div()
                        .flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            button(
                                "po-receive",
                                "Réceptionner (entrée en stock)",
                                Kind::Primary,
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| this.act("receive", cx)),
                            ),
                        )
                        .child(
                            button(
                                "po-cancel",
                                if self.confirm_cancel {
                                    "Oui, annuler"
                                } else {
                                    "Annuler la commande"
                                },
                                Kind::Danger,
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| this.act("cancel", cx)),
                            ),
                        ),
                );
            }
        } else {
            detail_pane = detail_pane.child(
                div()
                    .text_sm()
                    .text_color(rgb(c::muted()))
                    .child("Cliquez sur une commande pour voir son détail et la réceptionner."),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(tabs)
            .child(
                div()
                    .flex()
                    .gap_4()
                    .flex_1()
                    .overflow_hidden()
                    .child(list)
                    .child(detail_pane),
            )
            .child(status_line(&self.status))
    }
}
