use gpui::{
    div, px, rgb, white, AppContext, AsyncApp, Context, Entity, EventEmitter, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, Styled, WeakEntity, Window,
};
use rust_decimal::Decimal;
use serde_json::json;

use crate::api::Client;
use crate::input::TextInput;
use best_domain::{compute_invoice_totals, compute_line_tax, TaxGroup};

/// Emitted when the editor closes — shell swaps back to the invoice list.
pub struct EditorDone {
    pub saved: bool,
}

#[derive(Clone)]
struct ProductPick {
    id: String,
    label: String,
    price: Decimal,
    tax_group: TaxGroup,
}

#[derive(Clone)]
struct ClientPick {
    id: String,
    label: String,
}

struct LineRow {
    product: Option<usize>, // index into products; None = free-text line
    label_input: Entity<TextInput>,
    qty_input: Entity<TextInput>,
    price_input: Entity<TextInput>,
    discount_input: Entity<TextInput>,
    tax_group: TaxGroup,
}

/// What document this editor produces.
#[derive(Clone, Copy, PartialEq)]
pub enum EditorKind {
    Invoice,
    Quote,
}

pub struct InvoiceEditor {
    kind: EditorKind,
    client_api: Client,
    clients: Vec<ClientPick>,
    client_idx: usize,
    products: Vec<ProductPick>,
    lines: Vec<LineRow>,
    aib_applies: bool,
    status: String,
    busy: bool,
}

fn parse_tax(s: &str) -> TaxGroup {
    serde_json::from_str::<TaxGroup>(&format!("\"{s}\"")).unwrap_or(TaxGroup::B)
}

fn parse_decimal(s: &str) -> Decimal {
    s.trim().replace(',', ".").parse().unwrap_or_default()
}

impl InvoiceEditor {
    pub fn of_kind(kind: EditorKind, client: Client, cx: &mut Context<Self>) -> Self {
        let mut view = InvoiceEditor {
            kind,
            client_api: client,
            clients: Vec::new(),
            client_idx: 0,
            products: Vec::new(),
            lines: Vec::new(),
            aib_applies: true,
            status: "Chargement clients/produits…".into(),
            busy: false,
        };
        view.add_line(cx);
        let api = view.client_api.clone();
        cx.spawn(
            async move |this: WeakEntity<InvoiceEditor>, cx: &mut AsyncApp| {
                let clients = api.get("/clients").await;
                let products = api.get("/products").await;
                this.update(cx, |this, cx| {
                    if let Ok(v) = clients {
                        this.clients = v
                            .as_array()
                            .cloned()
                            .unwrap_or_default()
                            .iter()
                            .filter_map(|c| {
                                Some(ClientPick {
                                    id: c.get("id")?.as_str()?.to_string(),
                                    label: c.get("name")?.as_str()?.to_string(),
                                })
                            })
                            .collect();
                    }
                    if let Ok(v) = products {
                        this.products = v
                            .as_array()
                            .cloned()
                            .unwrap_or_default()
                            .iter()
                            .filter_map(|p| {
                                Some(ProductPick {
                                    id: p.get("id")?.as_str()?.to_string(),
                                    label: format!(
                                        "{} — {}",
                                        p.get("reference")?.as_str()?,
                                        p.get("name")?.as_str()?
                                    ),
                                    price: p
                                        .get("sale_price")
                                        .and_then(|s| s.as_str())
                                        .unwrap_or("0")
                                        .parse()
                                        .unwrap_or_default(),
                                    tax_group: parse_tax(
                                        p.get("tax_group").and_then(|s| s.as_str()).unwrap_or("B"),
                                    ),
                                })
                            })
                            .collect();
                    }
                    this.status = format!(
                        "{} clients · {} produits",
                        this.clients.len(),
                        this.products.len()
                    );
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
        view
    }

    fn add_line(&mut self, cx: &mut Context<Self>) {
        let product = if !self.products.is_empty() {
            Some(0)
        } else {
            None
        };
        let (label, price, tax) = product
            .and_then(|i| self.products.get(i))
            .map(|p| (p.label.clone(), p.price.to_string(), p.tax_group))
            .unwrap_or_else(|| (String::new(), "0".into(), TaxGroup::B));
        let label_input = cx.new(|cx| TextInput::new("Libellé", cx));
        label_input.update(cx, |i, _| i.text = label);
        let qty = cx.new(|cx| TextInput::new("Qté", cx).numeric(true));
        qty.update(cx, |i, _| i.text = "1".into());
        let price_input = cx.new(|cx| TextInput::new("PU", cx).numeric(true));
        price_input.update(cx, |i, _| i.text = price);
        let discount_input = cx.new(|cx| TextInput::new("Remise %", cx).numeric(true));
        discount_input.update(cx, |i, _| i.text = "0".into());
        self.lines.push(LineRow {
            product,
            label_input,
            qty_input: qty,
            price_input,
            discount_input,
            tax_group: tax,
        });
        cx.notify();
    }

    fn cycle_product(&mut self, line: usize, dir: i64, cx: &mut Context<Self>) {
        if self.products.is_empty() || line >= self.lines.len() {
            return;
        }
        let row = &mut self.lines[line];
        let n = self.products.len() as i64;
        let cur = row.product.unwrap_or(0) as i64;
        let next = (cur + dir).rem_euclid(n) as usize;
        row.product = Some(next);
        let p = &self.products[next];
        row.label_input.update(cx, |i, _| i.text = p.label.clone());
        row.price_input
            .update(cx, |i, _| i.text = p.price.to_string());
        row.tax_group = p.tax_group;
        cx.notify();
    }

    fn totals(&self, cx: &Context<Self>) -> best_domain::InvoiceTotals {
        let taxes: Vec<_> = self
            .lines
            .iter()
            .map(|l| {
                compute_line_tax(
                    l.tax_group,
                    parse_decimal(&l.qty_input.read(cx).text),
                    parse_decimal(&l.price_input.read(cx).text),
                    parse_decimal(&l.discount_input.read(cx).text),
                )
            })
            .collect();
        compute_invoice_totals(&taxes, self.aib_applies)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(client) = self.clients.get(self.client_idx) else {
            self.status = "Sélectionnez un client".into();
            cx.notify();
            return;
        };
        let client_id = client.id.clone();
        let lines: Vec<_> = self
            .lines
            .iter()
            .map(|l| {
                json!({
                    "product_id": l.product.and_then(|i| self.products.get(i)).map(|p| p.id.clone()),
                    "label": l.label_input.read(cx).text,
                    "quantity": parse_decimal(&l.qty_input.read(cx).text),
                    "unit_price": parse_decimal(&l.price_input.read(cx).text),
                    "discount": parse_decimal(&l.discount_input.read(cx).text),
                    "tax_group": format!("{:?}", l.tax_group),
                })
            })
            .collect();
        if lines.is_empty() {
            self.status = "Ajoutez au moins une ligne".into();
            cx.notify();
            return;
        }
        self.busy = true;
        self.status = "Enregistrement…".into();
        cx.notify();
        let api = self.client_api.clone();
        let aib = self.aib_applies;
        let kind = self.kind;
        let date = chrono::Utc::now().format("%Y-%m-%d").to_string();
        cx.spawn(
            async move |this: WeakEntity<InvoiceEditor>, cx: &mut AsyncApp| {
                let (path, body, doc) = match kind {
                    EditorKind::Invoice => (
                        "/invoices",
                        json!({
                            "type_prefix": "FA",
                            "client_id": client_id,
                            "agent_id": null,
                            "date": date,
                            "is_credit_note": false,
                            "credit_note_of": null,
                            "aib_applies": aib,
                            "lines": lines,
                        }),
                        "Facture",
                    ),
                    EditorKind::Quote => (
                        "/quotes",
                        json!({
                            "client_id": client_id,
                            "date": date,
                            "lines": lines,
                        }),
                        "Devis",
                    ),
                };
                let result = api.post(path, body).await;
                this.update(cx, |this, cx| {
                    this.busy = false;
                    match result {
                        Ok(v) => {
                            let num = v
                                .get("number")
                                .and_then(|s| s.as_str())
                                .unwrap_or("")
                                .to_string();
                            this.status = format!("{doc} {num} créé(e)");
                            cx.emit(EditorDone { saved: true });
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

    fn cycle_button(
        label: &'static str,
        base: &'static str,
        line: usize,
        dir: i64,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id((base, line))
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(0x30363d))
            .cursor_pointer()
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _e, _w, cx| {
                    this.cycle_product(line, dir, cx);
                }),
            )
    }
}

impl EventEmitter<EditorDone> for InvoiceEditor {}

impl Render for InvoiceEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let client_label = self
            .clients
            .get(self.client_idx)
            .map(|c| c.label.clone())
            .unwrap_or_else(|| "— client —".into());
        let totals = self.totals(cx);

        let mut lines_col = div().flex().flex_col().gap_2();
        for (i, row) in self.lines.iter().enumerate() {
            let mut line = div()
                .flex()
                .gap_2()
                .items_center()
                .p_2()
                .rounded_md()
                .bg(rgb(0x141a22));
            line = line.child(
                div()
                    .w(px(40.))
                    .flex()
                    .gap_1()
                    .child(Self::cycle_button("◀", "prev", i, -1, cx))
                    .child(Self::cycle_button("▶", "next", i, 1, cx)),
            );
            line = line.child(div().w(px(280.)).child(row.label_input.clone()));
            line = line.child(div().w(px(70.)).child(row.qty_input.clone()));
            line = line.child(div().w(px(110.)).child(row.price_input.clone()));
            line = line.child(div().w(px(90.)).child(row.discount_input.clone()));
            line = line.child(
                div()
                    .w(px(40.))
                    .text_sm()
                    .text_color(rgb(0x8b949e))
                    .child(format!("{:?}", row.tax_group)),
            );
            line = line.child(
                div()
                    .id(("del-line", i))
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(0x5c1f1f))
                    .cursor_pointer()
                    .child("✕")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            if i < this.lines.len() {
                                this.lines.remove(i);
                                cx.notify();
                            }
                        }),
                    ),
            );
            lines_col = lines_col.child(line);
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().text_xl().child(match self.kind {
                EditorKind::Invoice => "Nouvelle facture",
                EditorKind::Quote => "Nouveau devis",
            }))
            // client picker row
            .child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .child(div().text_sm().text_color(rgb(0x8b949e)).child("Client :"))
                    .child(
                        div()
                            .id("client-prev")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(0x30363d))
                            .cursor_pointer()
                            .child("◀")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    if !this.clients.is_empty() {
                                        this.client_idx = (this.client_idx + this.clients.len()
                                            - 1)
                                            % this.clients.len();
                                        cx.notify();
                                    }
                                }),
                            ),
                    )
                    .child(div().w(px(260.)).child(client_label))
                    .child(
                        div()
                            .id("client-next")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(0x30363d))
                            .cursor_pointer()
                            .child("▶")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    if !this.clients.is_empty() {
                                        this.client_idx =
                                            (this.client_idx + 1) % this.clients.len();
                                        cx.notify();
                                    }
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("aib-toggle")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(if self.aib_applies {
                                rgb(0x2f81f7)
                            } else {
                                rgb(0x30363d)
                            })
                            .cursor_pointer()
                            .child(if self.aib_applies {
                                "AIB 1% : oui"
                            } else {
                                "AIB 1% : non"
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    this.aib_applies = !this.aib_applies;
                                    cx.notify();
                                }),
                            ),
                    ),
            )
            .child(lines_col)
            .child(
                div()
                    .id("add-line")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(0x30363d))
                    .cursor_pointer()
                    .w(px(120.))
                    .child("+ Ligne")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            this.add_line(cx);
                        }),
                    ),
            )
            // totals block — same fiscal math as the server (best-domain)
            .child(
                div()
                    .flex()
                    .gap_6()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(0x1c2128))
                    .child(div().child(format!("Total HT : {}", totals.total_ht)))
                    .child(div().child(format!("TVA : {}", totals.total_vat)))
                    .child(div().child(format!("TTC : {}", totals.total_ttc)))
                    .child(div().child(format!("AIB : {}", totals.aib)))
                    .child(
                        div()
                            .text_color(rgb(0x6fd08c))
                            .child(format!("Net à payer : {}", totals.net_a_payer)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .id("save-invoice")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0x2f81f7))
                            .text_color(white())
                            .cursor_pointer()
                            .child(if self.busy {
                                "Enregistrement…"
                            } else {
                                "Enregistrer"
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    this.save(cx);
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("cancel-invoice")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0x30363d))
                            .cursor_pointer()
                            .child("Annuler")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|_this, _e, _w, cx| {
                                    cx.emit(EditorDone { saved: false });
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x8b949e))
                    .child(self.status.clone()),
            )
    }
}
