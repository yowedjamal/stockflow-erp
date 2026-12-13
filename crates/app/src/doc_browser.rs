//! Sales document browser — tabs Factures / Devis / Commandes / BL, row click
//! → detail + lifecycle actions (normalize, avoir, void, to-order, to-invoice,
//! to-delivery, mark-delivered). Replaces the legacy FEN_* document windows.

use gpui::{
    div, px, rgb, white, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    WeakEntity, Window,
};
use serde_json::{Map, Value};

use crate::api::Client;
use crate::input::TextInput;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Invoices,
    Quotes,
    Orders,
    Deliveries,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Invoices, Tab::Quotes, Tab::Orders, Tab::Deliveries];
    fn label(self) -> &'static str {
        match self {
            Tab::Invoices => "Factures",
            Tab::Quotes => "Devis",
            Tab::Orders => "Commandes",
            Tab::Deliveries => "Bons de livraison",
        }
    }
    fn path(self) -> &'static str {
        match self {
            Tab::Invoices => "/invoices",
            Tab::Quotes => "/quotes",
            Tab::Orders => "/orders",
            Tab::Deliveries => "/delivery-notes",
        }
    }
}

/// Lifecycle action on a document row.
#[derive(Clone, Copy)]
enum Action {
    Normalize,
    CreditNote,
    Void,
    ToOrder,
    ToInvoice,
    ToDelivery,
    Delivered,
}

impl Action {
    fn label(&self) -> &'static str {
        match self {
            Action::Normalize => "Normaliser",
            Action::CreditNote => "Créer un avoir",
            Action::Void => "Annuler",
            Action::ToOrder => "→ Commande",
            Action::ToInvoice => "→ Facture",
            Action::ToDelivery => "→ Bon de livraison",
            Action::Delivered => "Marquer livré",
        }
    }
    fn path(&self, id: &str) -> String {
        match self {
            Action::Normalize => format!("/invoices/{id}/normalize"),
            Action::CreditNote => format!("/invoices/{id}/credit-note"),
            Action::Void => format!("/delivery-notes/{id}/void"), // per-doc below
            Action::ToOrder => format!("/quotes/{id}/to-order"),
            Action::ToInvoice => format!("/orders/{id}/to-invoice"),
            Action::ToDelivery => format!("/orders/{id}/to-delivery"),
            Action::Delivered => format!("/delivery-notes/{id}/delivered"),
        }
    }
}

pub struct DocBrowser {
    client: Client,
    tab: Tab,
    rows: Vec<Map<String, Value>>,
    detail: Option<(String, Value)>, // (doc id, detail json)
    detail_lines: Vec<Map<String, Value>>,
    void_reason: Entity<TextInput>,
    status: String,
}

impl DocBrowser {
    pub fn new(client: Client, cx: &mut Context<Self>) -> Self {
        let view = DocBrowser {
            client,
            tab: Tab::Invoices,
            rows: Vec::new(),
            detail: None,
            detail_lines: Vec::new(),
            void_reason: cx.new(|cx| TextInput::new("Motif d'annulation", cx)),
            status: String::new(),
        };
        view.load(cx);
        view
    }

    fn load(&self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        let path = self.tab.path();
        cx.spawn(
            async move |this: WeakEntity<DocBrowser>, cx: &mut AsyncApp| {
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
                            this.status = format!("{} documents", this.rows.len());
                        }
                        Err(e) => this.status = format!("Erreur : {e}"),
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn open(&mut self, id: String, cx: &mut Context<Self>) {
        let api = self.client.clone();
        let path = format!("{}/{id}", self.tab.path());
        cx.spawn(
            async move |this: WeakEntity<DocBrowser>, cx: &mut AsyncApp| {
                let r = api.get(&path).await;
                this.update(cx, |this, cx| {
                    if let Ok(v) = r {
                        let doc_key = match this.tab {
                            Tab::Invoices => "invoice",
                            Tab::Quotes => "quote",
                            Tab::Orders => "order",
                            Tab::Deliveries => "note",
                        };
                        this.detail_lines = v["lines"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default()
                            .into_iter()
                            .filter_map(|x| x.as_object().cloned())
                            .collect();
                        this.detail = Some((id, v[doc_key].clone()));
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some((id, _)) = &self.detail else { return };
        let api = self.client.clone();
        let id = id.clone();
        let mut path = action.path(&id);
        let body = match action {
            Action::Void => {
                if self.tab == Tab::Invoices {
                    path = format!("/invoices/{id}/void");
                }
                serde_json::json!({"reason": self.void_reason.read(cx).text})
            }
            Action::ToInvoice => serde_json::json!({"type_prefix": "FA", "aib_applies": true}),
            _ => serde_json::json!({}),
        };
        self.status = "…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<DocBrowser>, cx: &mut AsyncApp| {
                let r = api.post(&path, body).await;
                this.update(cx, |this, cx| {
                    match r {
                        Ok(v) => {
                            let num = v["number"].as_str().unwrap_or("");
                            this.status = if num.is_empty() {
                                "OK".into()
                            } else {
                                format!("→ {num}")
                            };
                            this.detail = None;
                            this.load(cx);
                        }
                        Err(e) => this.status = format!("Erreur : {e}"),
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn actions_for(&self) -> Vec<Action> {
        match self.tab {
            Tab::Invoices => vec![Action::Normalize, Action::CreditNote, Action::Void],
            Tab::Quotes => vec![Action::ToOrder],
            Tab::Orders => vec![Action::ToDelivery, Action::ToInvoice],
            Tab::Deliveries => vec![Action::Delivered, Action::Void],
        }
    }
}

impl Render for DocBrowser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // tabs
        let mut tabs = div().flex().gap_2();
        for (i, t) in Tab::ALL.iter().enumerate() {
            let active = *t == self.tab;
            tabs = tabs.child(
                div()
                    .id(("tab", i))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(if active { rgb(0x2f81f7) } else { rgb(0x30363d) })
                    .cursor_pointer()
                    .child(t.label())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            this.tab = *t;
                            this.detail = None;
                            this.load(cx);
                            cx.notify();
                        }),
                    ),
            );
        }

        // list
        let mut list = div()
            .flex()
            .flex_col()
            .id("doc-list")
            .overflow_y_scroll()
            .w(px(460.))
            .gap_1();
        for (i, row) in self.rows.iter().enumerate() {
            let num = row
                .get("number")
                .and_then(|v| v.as_str())
                .unwrap_or("?")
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
            let id = row
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            list = list.child(
                div()
                    .id(SharedString::from(format!("doc-{i}")))
                    .p_2()
                    .rounded_md()
                    .bg(if i % 2 == 0 {
                        rgb(0x141a22)
                    } else {
                        rgb(0x10151c)
                    })
                    .cursor_pointer()
                    .flex()
                    .gap_3()
                    .child(div().w(px(120.)).child(num))
                    .child(div().w(px(100.)).child(date))
                    .child(div().text_color(rgb(0x8b949e)).child(st))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            this.open(id.clone(), cx);
                        }),
                    ),
            );
        }

        // detail pane
        let mut detail_pane = div().flex_1().flex().flex_col().gap_3();
        if let Some((_, doc)) = &self.detail {
            let mut fields = div().flex().flex_col().gap_1().text_sm();
            for (k, v) in doc.as_object().cloned().unwrap_or_default() {
                if matches!(k.as_str(), "id" | "client_id" | "type_id" | "created_by") {
                    continue;
                }
                let val = match v {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                fields = fields.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().w(px(150.)).text_color(rgb(0x8b949e)).child(k))
                        .child(div().child(val)),
                );
            }
            detail_pane = detail_pane.child(fields);
            for l in &self.detail_lines {
                let line = format!(
                    "{} × {} @ {} ({})",
                    l.get("quantity").and_then(|v| v.as_str()).unwrap_or(""),
                    l.get("label").and_then(|v| v.as_str()).unwrap_or(""),
                    l.get("unit_price").and_then(|v| v.as_str()).unwrap_or(""),
                    l.get("tax_group")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default(),
                );
                detail_pane =
                    detail_pane.child(div().text_sm().text_color(rgb(0x8b949e)).child(line));
            }
            let mut actions = div().flex().gap_2().flex_wrap();
            for a in self.actions_for() {
                actions = actions.child(
                    div()
                        .id(SharedString::from(a.label()))
                        .px_3()
                        .py_1p5()
                        .rounded_md()
                        .bg(rgb(0x2f81f7))
                        .text_color(white())
                        .cursor_pointer()
                        .child(a.label())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _e, _w, cx| {
                                this.act(a, cx);
                            }),
                        ),
                );
            }
            detail_pane = detail_pane.child(actions);
            detail_pane = detail_pane.child(div().w(px(220.)).child(self.void_reason.clone()));
        } else {
            detail_pane = detail_pane.child(
                div()
                    .text_sm()
                    .text_color(rgb(0x8b949e))
                    .child("Sélectionnez un document"),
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
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x8b949e))
                    .child(self.status.clone()),
            )
    }
}
