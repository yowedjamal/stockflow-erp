//! Achats — supplier purchase orders and goods receipts. Row click → detail
//! and lifecycle actions (receive → posts stock in, cancel). Create buttons
//! live in the shell toolbar (editor + supplier form).

use gpui::{
    div, px, rgb, AsyncApp, Context, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
};
use serde_json::{Map, Value};

use crate::api::Client;
use crate::ui::{
    button, c, cell_text, detail_fields, friendly_error, lines_table, status_badge, status_line,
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

    /// Fetch the printable HTML, write it to a temp file and open it — the
    /// browser pops the print dialog automatically.
    fn print_doc(&mut self, cx: &mut Context<Self>) {
        let Some((id, doc)) = &self.detail else {
            return;
        };
        let path = format!("/print/purchase-orders/{id}");
        let number = doc["number"].as_str().unwrap_or("document").to_string();
        let api = self.client.clone();
        self.status = "Préparation du document…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<PurchasesView>, cx: &mut AsyncApp| {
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

    fn act(&mut self, action: &'static str, cx: &mut Context<Self>) {
        let Some((id, _)) = &self.detail else { return };
        if action == "print" {
            self.print_doc(cx);
            return;
        }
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
                .on_click(cx.listener(move |this, _e, _w, cx| {
                    this.tab = *t;
                    this.detail = None;
                    this.confirm_cancel = false;
                    this.status = String::new();
                    this.load(cx);
                    cx.notify();
                })),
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
                    .child(
                        div()
                            .w(px(110.))
                            .whitespace_nowrap()
                            .child(num),
                    )
                    .child(
                        div()
                            .w(px(150.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(who),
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
                    .child(div().flex_1().child(total))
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
            let supplier = obj
                .get("supplier_name")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();

            let mut body = div()
                .id("po-detail-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_4();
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
                    .child(div().flex_1())
                    .child(div().text_color(rgb(c::muted())).child(supplier)),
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
                        .child(lines_table(&self.detail_lines, "unit_cost")),
                );
            }
            detail_pane = detail_pane.child(body);

            // actions pinned at the bottom — always visible
            {
                let mut actions = div()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(rgb(c::border()))
                    .pt_3()
                    .flex()
                    .gap_2()
                    .flex_wrap();
                if st == "open" {
                    actions = actions
                        .child(
                            button(
                                "po-receive",
                                "Réceptionner (entrée en stock)",
                                Kind::Primary,
                            )
                            .on_click(cx.listener(|this, _e, _w, cx| this.act("receive", cx))),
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
                            .on_click(cx.listener(|this, _e, _w, cx| this.act("cancel", cx))),
                        );
                }
                detail_pane = detail_pane.child(
                    actions.child(
                        button("po-print", "Imprimer", Kind::Secondary)
                            .on_click(cx.listener(|this, _e, _w, cx| this.act("print", cx))),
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
