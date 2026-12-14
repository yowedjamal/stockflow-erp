//! Sales document browser — tabs Factures / Devis / Commandes / BL, row click
//! → detail + lifecycle actions (normalize, avoir, void, to-order, to-invoice,
//! to-delivery, mark-delivered). Replaces the legacy FEN_* document windows.

use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
};
use serde_json::{Map, Value};

use crate::api::Client;
use crate::combo::Combo;
use crate::input::TextInput;
use gpui::prelude::FluentBuilder;

use crate::ui::{
    badge, button, c, cell_text, detail_fields, field, friendly_error, lines_table, status_badge,
    status_line, Kind,
};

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
    Pay,
    CreditNote,
    Void,
    ToOrder,
    ToInvoice,
    ToDelivery,
    Delivered,
    Print,
}

impl Action {
    fn label(&self) -> &'static str {
        match self {
            Action::Normalize => "Certifier auprès de la DGI",
            Action::Pay => "Encaisser un règlement",
            Action::CreditNote => "Faire un avoir (corriger)",
            Action::Void => "Annuler le document",
            Action::ToOrder => "→ Commande",
            Action::ToInvoice => "→ Facture",
            Action::ToDelivery => "→ Bon de livraison",
            Action::Delivered => "Marquer comme livré",
            Action::Print => "Imprimer",
        }
    }
    fn path(&self, id: &str) -> String {
        match self {
            Action::Normalize => format!("/invoices/{id}/normalize"),
            Action::Pay => format!("/invoices/{id}/payments"),
            Action::CreditNote => format!("/invoices/{id}/credit-note"),
            Action::Void => format!("/delivery-notes/{id}/void"), // per-doc below
            Action::ToOrder => format!("/quotes/{id}/to-order"),
            Action::ToInvoice => format!("/orders/{id}/to-invoice"),
            Action::ToDelivery => format!("/orders/{id}/to-delivery"),
            Action::Delivered => format!("/delivery-notes/{id}/delivered"),
            Action::Print => String::new(), // GET /print/... — handled in print_doc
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
    confirm_void: bool,
    pay_open: bool,
    pay_amount: Entity<TextInput>,
    pay_mode: Entity<Combo>,
    pay_modes: Vec<(String, String)>, // (id, name)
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
            void_reason: cx.new(|cx| TextInput::new("ex. erreur de saisie", cx)),
            confirm_void: false,
            pay_open: false,
            pay_amount: cx.new(|cx| TextInput::new("Montant reçu (FCFA)", cx).numeric(true)),
            pay_mode: cx.new(|cx| Combo::new("Moyen de paiement…", cx)),
            pay_modes: Vec::new(),
            status: String::new(),
        };
        view.load(cx);
        view.load_modes(cx);
        view
    }

    fn load_modes(&self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        cx.spawn(
            async move |this: WeakEntity<DocBrowser>, cx: &mut AsyncApp| {
                if let Ok(v) = api.get("/payment-modes").await {
                    this.update(cx, |this, cx| {
                        let arr = v.as_array().cloned().unwrap_or_default();
                        this.pay_modes = arr
                            .iter()
                            .filter_map(|m| {
                                Some((
                                    m["id"].as_str()?.to_string(),
                                    m["name"].as_str()?.to_string(),
                                ))
                            })
                            .collect();
                        let labels: Vec<String> =
                            this.pay_modes.iter().map(|(_, n)| n.clone()).collect();
                        this.pay_mode.update(cx, |c, cx| c.set_items(labels, cx));
                        cx.notify();
                    })
                    .ok();
                }
            },
        )
        .detach();
    }

    fn submit_payment(&mut self, cx: &mut Context<Self>) {
        let Some((id, _)) = &self.detail else { return };
        let amount: f64 = self
            .pay_amount
            .read(cx)
            .text
            .trim()
            .replace(',', ".")
            .parse()
            .unwrap_or_default();
        if amount <= 0.0 {
            self.status = "⚠ Indiquez le montant reçu.".into();
            cx.notify();
            return;
        }
        let Some(mode) = self
            .pay_mode
            .read(cx)
            .selected()
            .and_then(|i| self.pay_modes.get(i))
        else {
            self.status = "⚠ Choisissez le moyen de paiement (espèces, Mobile Money…).".into();
            cx.notify();
            return;
        };
        let mode_id = mode.0.clone();
        let inv_id = id.clone();
        let api = self.client.clone();
        let date = chrono::Utc::now().format("%Y-%m-%d").to_string();
        self.status = "Enregistrement du règlement…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<DocBrowser>, cx: &mut AsyncApp| {
                let r = api
                    .post(
                        &format!("/invoices/{inv_id}/payments"),
                        serde_json::json!({
                            // Decimal is serde-with-str — send a string, not a number.
                            "mode_id": mode_id, "amount": amount.to_string(), "date": date,
                        }),
                    )
                    .await;
                this.update(cx, |this, cx| {
                    match r {
                        Ok(v) => {
                            this.status = format!(
                                "✓ Règlement {} enregistré.",
                                v["number"].as_str().unwrap_or("")
                            );
                            this.pay_open = false;
                            this.pay_amount.update(cx, |i, cx| i.set_text("", cx));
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

    /// Fetch the printable HTML, write it to a temp file and open it in the
    /// browser — window.print() pops the print dialog automatically.
    fn print_doc(&mut self, cx: &mut Context<Self>) {
        let Some((id, doc)) = &self.detail else {
            return;
        };
        let path = format!("/print{}/{id}", self.tab.path());
        let number = doc["number"].as_str().unwrap_or("document").to_string();
        let api = self.client.clone();
        self.status = "Préparation du document…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<DocBrowser>, cx: &mut AsyncApp| {
                let r = api.get_raw(&path).await;
                this.update(cx, |this, cx| {
                    match r {
                        Ok(html) => {
                            let file =
                                std::env::temp_dir().join(format!("stockflow-{number}.html"));
                            match std::fs::write(&file, html)
                                .map_err(|e| e.to_string())
                                .and_then(|_| {
                                    std::process::Command::new("cmd")
                                        .args(["/c", "start", "", &file.to_string_lossy()])
                                        .spawn()
                                        .map_err(|e| e.to_string())
                                }) {
                                Ok(_) => {
                                    this.status =
                                        "✓ Document ouvert — la boîte d'impression s'affiche."
                                            .into()
                                }
                                Err(e) => this.status = format!("⚠ Impression impossible : {e}"),
                            }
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

    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some((id, _)) = &self.detail else { return };
        if matches!(action, Action::Print) {
            self.print_doc(cx);
            return;
        }
        if matches!(action, Action::Pay) {
            self.pay_open = !self.pay_open;
            self.confirm_void = false;
            cx.notify();
            return;
        }
        if matches!(action, Action::Void) {
            if !self.confirm_void {
                self.confirm_void = true;
                self.status = "⚠ Cette action est définitive. Écrivez le motif, puis cliquez sur « Oui, annuler ».".into();
                cx.notify();
                return;
            }
            if self.void_reason.read(cx).text.trim().is_empty() {
                self.status = "⚠ Écrivez le motif de l'annulation avant de confirmer.".into();
                cx.notify();
                return;
            }
        }
        self.confirm_void = false;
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
            Action::ToInvoice => serde_json::json!({"type_prefix": "FA", "aib_applies": false}),
            _ => serde_json::json!({}),
        };
        self.status = "En cours…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<DocBrowser>, cx: &mut AsyncApp| {
                let r = api.post(&path, body).await;
                this.update(cx, |this, cx| {
                    match r {
                        Ok(v) => {
                            let num = v["number"].as_str().unwrap_or("");
                            this.status = if num.is_empty() {
                                "✓ Fait.".into()
                            } else {
                                format!("✓ Créé : {num}")
                            };
                            // Keep the pane open and refresh it for in-place
                            // actions (certify, encaisser); conversions replace
                            // the document, so the pane closes there.
                            if matches!(action, Action::Normalize | Action::Pay) {
                                this.open(id.clone(), cx);
                                // After certification, open the printable
                                // invoice — it carries the MECeF band.
                                if matches!(action, Action::Normalize) {
                                    this.print_doc(cx);
                                }
                            } else {
                                this.detail = None;
                            }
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

    fn actions_for(&self) -> Vec<Action> {
        let st = self
            .detail
            .as_ref()
            .and_then(|(_, d)| d["status"].as_str())
            .unwrap_or_default();
        let mut out = if st == "voided" {
            Vec::new()
        } else {
            match self.tab {
                Tab::Invoices if st == "normalized" => {
                    vec![Action::Pay, Action::CreditNote, Action::Void]
                }
                Tab::Invoices => vec![
                    Action::Normalize,
                    Action::Pay,
                    Action::CreditNote,
                    Action::Void,
                ],
                Tab::Quotes => vec![Action::ToOrder],
                Tab::Orders => vec![Action::ToDelivery, Action::ToInvoice],
                Tab::Deliveries => vec![Action::Delivered, Action::Void],
            }
        };
        out.push(Action::Print);
        out
    }
}

impl Render for DocBrowser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // tabs
        let mut tabs = div().flex().gap_2().flex_wrap();
        for (i, t) in Tab::ALL.iter().enumerate() {
            let active = *t == self.tab;
            tabs = tabs.child(
                button(
                    ("tab", i),
                    t.label(),
                    if active {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                )
                .on_click(cx.listener(move |this, _e, _w, cx| {
                    this.tab = *t;
                    this.detail = None;
                    this.confirm_void = false;
                    this.pay_open = false;
                    this.status = String::new();
                    this.load(cx);
                    cx.notify();
                })),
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
                        rgb(crate::ui::c::row_a())
                    } else {
                        rgb(crate::ui::c::row_b())
                    })
                    .cursor_pointer()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .w(px(120.))
                            .whitespace_nowrap()
                            .child(num),
                    )
                    .child(
                        div()
                            .w(px(100.))
                            .whitespace_nowrap()
                            .child(cell_text("date", &Value::String(date))),
                    )
                    .child(
                        div()
                            .w(px(130.))
                            .whitespace_nowrap()
                            .text_color(rgb(c::muted()))
                            .child(cell_text("status", &Value::String(st))),
                    )
                    .on_click(cx.listener(move |this, _e, _w, cx| {
                        this.open(id.clone(), cx);
                    })),
            );
        }

        // detail pane — header + fields + lines scroll; actions pinned at bottom
        let mut detail_pane = div().flex_1().flex().flex_col().overflow_hidden().gap_3();
        if let Some((_, doc)) = &self.detail {
            let obj = doc.as_object().cloned().unwrap_or_default();
            let number = obj
                .get("number")
                .and_then(|v| v.as_str())
                .unwrap_or("?")
                .to_string();
            let st = obj
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let client = obj
                .get("client_name")
                .or_else(|| obj.get("supplier_name"))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let is_credit_note = obj
                .get("is_credit_note")
                .and_then(|v| v.as_i64().or_else(|| v.as_bool().map(|b| b as i64)))
                == Some(1);

            let mut body = div()
                .id("doc-detail-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_4();

            // header: number + status badge + tiers name
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .flex_wrap()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(number),
                    )
                    .child(status_badge(&st))
                    .when(is_credit_note, |d| d.child(badge("Avoir", Kind::Secondary)))
                    .child(div().flex_1())
                    .child(div().text_color(rgb(c::muted())).child(client)),
            );

            body = body.child(detail_fields(&obj));

            if !self.detail_lines.is_empty() {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(rgb(c::muted()))
                                .child("Lignes"),
                        )
                        .child(lines_table(&self.detail_lines, "unit_price")),
                );
            }

            if self.pay_open {
                body = body.child(
                    div()
                        .flex()
                        .gap_3()
                        .items_end()
                        .flex_wrap()
                        .p_3()
                        .rounded_md()
                        .bg(rgb(c::panel()))
                        .border_1()
                        .border_color(rgb(c::border()))
                        .child(div().w(px(180.)).child(field(
                            "Montant reçu (FCFA)",
                            None,
                            self.pay_amount.clone(),
                        )))
                        .child(div().w(px(220.)).child(field(
                            "Moyen de paiement",
                            None,
                            self.pay_mode.clone(),
                        )))
                        .child(
                            button("pay-submit", "Valider l'encaissement", Kind::Primary)
                                .on_click(cx.listener(|this, _e, _w, cx| this.submit_payment(cx))),
                        ),
                );
            }
            if self.confirm_void {
                body = body.child(div().w(px(360.)).child(crate::ui::field(
                    "Motif de l'annulation *",
                    None,
                    self.void_reason.clone(),
                )));
            }
            detail_pane = detail_pane.child(body);

            // actions pinned at the bottom — work buttons on the left,
            // corrections + the destructive one pushed to the right.
            let actions_list = self.actions_for();
            if !actions_list.is_empty() {
                let mut actions = div()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(rgb(c::border()))
                    .pt_3()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .items_center();
                for a in actions_list
                    .iter()
                    .filter(|a| !matches!(a, Action::Void | Action::CreditNote | Action::Print))
                {
                    let a = *a;
                    actions = actions.child(
                        button(SharedString::from(a.label()), a.label(), Kind::Primary)
                            .on_click(cx.listener(move |this, _e, _w, cx| {
                                this.act(a, cx);
                            })),
                    );
                }
                if actions_list.iter().any(|a| matches!(a, Action::Print)) {
                    actions = actions.child(
                        button("a-print", "Imprimer", Kind::Secondary)
                            .on_click(cx.listener(|this, _e, _w, cx| this.act(Action::Print, cx))),
                    );
                }
                actions = actions.child(div().flex_1());
                if actions_list
                    .iter()
                    .any(|a| matches!(a, Action::CreditNote))
                {
                    actions = actions.child(
                        button(
                            "a-cn",
                            "Faire un avoir (corriger)",
                            Kind::Secondary,
                        )
                        .on_click(cx.listener(|this, _e, _w, cx| {
                            this.act(Action::CreditNote, cx)
                        })),
                    );
                }
                if actions_list.iter().any(|a| matches!(a, Action::Void)) {
                    let label = if self.confirm_void {
                        "Oui, annuler"
                    } else {
                        "Annuler le document"
                    };
                    actions = actions.child(
                        button("a-void", label, Kind::Danger).on_click(
                            cx.listener(|this, _e, _w, cx| this.act(Action::Void, cx)),
                        ),
                    );
                }
                detail_pane = detail_pane.child(actions);
            }
        } else {
            detail_pane = detail_pane.child(
                div()
                    .text_sm()
                    .text_color(rgb(crate::ui::c::muted()))
                    .child("Cliquez sur un document dans la liste pour voir son détail et les actions possibles."),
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
