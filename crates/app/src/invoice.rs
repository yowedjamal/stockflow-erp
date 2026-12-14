use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, EventEmitter, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled,
    Subscription, WeakEntity, Window,
};
use rust_decimal::Decimal;
use serde_json::json;

use crate::api::Client;
use crate::combo::{Combo, Picked};
use crate::input::{Changed, TextInput};
use crate::ui::{
    button, c, card, fcfa, field, friendly_error, money_dec, status_line, tax_label, title, Kind,
};
use best_domain::{compute_invoice_totals, compute_line_tax, TaxGroup};

/// Emitted when the editor closes — shell swaps back to the document list.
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
    combo: Entity<Combo>,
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
    PurchaseOrder,
}

pub struct InvoiceEditor {
    kind: EditorKind,
    client_api: Client,
    clients: Vec<ClientPick>,
    client_combo: Entity<Combo>,
    products: Vec<ProductPick>,
    lines: Vec<LineRow>,
    aib_applies: bool,
    status: String,
    busy: bool,
    _subs: Vec<Subscription>,
}

fn parse_tax(s: &str) -> TaxGroup {
    serde_json::from_str::<TaxGroup>(&format!("\"{s}\"")).unwrap_or(TaxGroup::B)
}

fn parse_decimal(s: &str) -> Decimal {
    s.trim().replace(',', ".").parse().unwrap_or_default()
}

impl InvoiceEditor {
    pub fn of_kind(kind: EditorKind, client: Client, cx: &mut Context<Self>) -> Self {
        let client_combo = cx.new(|cx| {
            Combo::new(
                if kind == EditorKind::PurchaseOrder {
                    "Choisir le fournisseur…"
                } else {
                    "Choisir le client…"
                },
                cx,
            )
        });
        let mut view = InvoiceEditor {
            kind,
            client_api: client,
            clients: Vec::new(),
            client_combo,
            products: Vec::new(),
            lines: Vec::new(),
            aib_applies: false,
            status: "Chargement des clients et produits…".into(),
            busy: false,
            _subs: Vec::new(),
        };
        view.add_line(cx);
        let api = view.client_api.clone();
        cx.spawn(
            async move |this: WeakEntity<InvoiceEditor>, cx: &mut AsyncApp| {
                let parties_path = if kind == EditorKind::PurchaseOrder {
                    "/suppliers"
                } else {
                    "/clients"
                };
                let clients = api.get(parties_path).await;
                let products = api.get("/products").await;
                this.update(cx, |this, cx| {
                    let mut err = None;
                    match clients {
                        Ok(v) => {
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
                                .collect()
                        }
                        Err(e) => err = Some(friendly_error(&e)),
                    }
                    match products {
                        Ok(v) => {
                            this.products = v
                                .as_array()
                                .cloned()
                                .unwrap_or_default()
                                .iter()
                                .filter_map(|p| {
                                    let price: Decimal = p
                                        .get(if kind == EditorKind::PurchaseOrder {
                                            "purchase_price"
                                        } else {
                                            "sale_price"
                                        })
                                        .and_then(|s| s.as_str())
                                        .unwrap_or("0")
                                        .parse()
                                        .unwrap_or_default();
                                    Some(ProductPick {
                                        id: p.get("id")?.as_str()?.to_string(),
                                        label: format!(
                                            "{} — {} · {} FCFA",
                                            p.get("reference")?.as_str()?,
                                            p.get("name")?.as_str()?,
                                            money_dec(price)
                                        ),
                                        price,
                                        tax_group: parse_tax(
                                            p.get("tax_group")
                                                .and_then(|s| s.as_str())
                                                .unwrap_or("B"),
                                        ),
                                    })
                                })
                                .collect()
                        }
                        Err(e) => err = Some(friendly_error(&e)),
                    }
                    let labels: Vec<String> =
                        this.clients.iter().map(|c| c.label.clone()).collect();
                    this.client_combo
                        .update(cx, |c, cx| c.set_items(labels, cx));
                    let plabels: Vec<String> =
                        this.products.iter().map(|p| p.label.clone()).collect();
                    for l in &this.lines {
                        l.combo.update(cx, |c, cx| c.set_items(plabels.clone(), cx));
                    }
                    this.status = match err {
                        Some(e) => e,
                        None if this.clients.is_empty() => {
                            if kind == EditorKind::PurchaseOrder {
                                "⚠ Aucun fournisseur enregistré. Ajoutez-en un avec « + Nouveau fournisseur »."
                                    .into()
                            } else {
                                "⚠ Aucun client enregistré. Créez d'abord un client (menu Tiers)."
                                    .into()
                            }
                        }
                        None if this.products.is_empty() => {
                            "⚠ Aucun produit enregistré. Créez d'abord un produit (menu Catalogue)."
                                .into()
                        }
                        None => String::new(),
                    };
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
        view
    }

    fn add_line(&mut self, cx: &mut Context<Self>) {
        let labels: Vec<String> = self.products.iter().map(|p| p.label.clone()).collect();
        let combo = cx.new(|cx| Combo::new("Choisir un produit…", cx));
        combo.update(cx, |c, cx| c.set_items(labels, cx));
        let qty = cx.new(|cx| TextInput::new("1", cx).numeric(true));
        qty.update(cx, |i, cx| i.set_text("1", cx));
        let price_input = cx.new(|cx| TextInput::new("0", cx).numeric(true));
        let discount_input = cx.new(|cx| TextInput::new("0", cx).numeric(true));
        discount_input.update(cx, |i, cx| i.set_text("0", cx));
        for e in [&qty, &price_input, &discount_input] {
            let sub = cx.subscribe(e, |_this, _e, _c: &Changed, cx| cx.notify());
            self._subs.push(sub);
        }
        let idx_combo = combo.clone();
        let sub = cx.subscribe(&combo, move |this, _e, p: &Picked, cx| {
            this.apply_product(&idx_combo, p.0, cx);
        });
        self._subs.push(sub);
        self.lines.push(LineRow {
            combo,
            qty_input: qty,
            price_input,
            discount_input,
            tax_group: TaxGroup::B,
        });
        cx.notify();
    }

    fn apply_product(&mut self, combo: &Entity<Combo>, pi: usize, cx: &mut Context<Self>) {
        let Some(p) = self.products.get(pi).cloned() else {
            return;
        };
        if let Some(row) = self.lines.iter_mut().find(|l| &l.combo == combo) {
            row.price_input
                .update(cx, |i, cx| i.set_text(p.price.normalize().to_string(), cx));
            row.tax_group = p.tax_group;
        }
        cx.notify();
    }

    fn totals(&self, cx: &Context<Self>) -> (best_domain::InvoiceTotals, Vec<Decimal>) {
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
        let per_line = taxes.iter().map(|t| t.total_ttc).collect();
        (compute_invoice_totals(&taxes, self.aib_applies), per_line)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(client) = self
            .client_combo
            .read(cx)
            .selected()
            .and_then(|i| self.clients.get(i))
        else {
            self.status = if self.kind == EditorKind::PurchaseOrder {
                "⚠ Choisissez d'abord le fournisseur en haut de la page.".into()
            } else {
                "⚠ Choisissez d'abord le client en haut de la page.".into()
            };
            cx.notify();
            return;
        };
        let client_id = client.id.clone();
        let mut lines = Vec::new();
        for (n, l) in self.lines.iter().enumerate() {
            let Some(p) = l
                .combo
                .read(cx)
                .selected()
                .and_then(|i| self.products.get(i))
            else {
                self.status = format!(
                    "⚠ Ligne {} : choisissez un produit (ou supprimez la ligne).",
                    n + 1
                );
                cx.notify();
                return;
            };
            let qty = parse_decimal(&l.qty_input.read(cx).text);
            if qty <= Decimal::ZERO {
                self.status = format!("⚠ Ligne {} : la quantité doit être supérieure à 0.", n + 1);
                cx.notify();
                return;
            }
            lines.push(json!({
                "product_id": p.id,
                "label": p.label.split(" — ").nth(1).and_then(|s| s.split(" · ").next()).unwrap_or(&p.label),
                "quantity": qty,
                "unit_price": parse_decimal(&l.price_input.read(cx).text),
                "discount": parse_decimal(&l.discount_input.read(cx).text),
                "tax_group": format!("{:?}", l.tax_group),
            }));
        }
        if lines.is_empty() {
            self.status =
                "⚠ Ajoutez au moins une ligne avec le bouton « + Ajouter une ligne ».".into();
            cx.notify();
            return;
        }
        self.busy = true;
        self.status = "Enregistrement en cours…".into();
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
                        json!({ "client_id": client_id, "date": date, "lines": lines }),
                        "Devis",
                    ),
                    EditorKind::PurchaseOrder => (
                        "/purchase-orders",
                        json!({
                            "supplier_id": client_id,
                            "date": date,
                            "lines": lines
                                .iter()
                                .map(|l| json!({
                                    "product_id": l["product_id"],
                                    "label": l["label"],
                                    "quantity": l["quantity"],
                                    "unit_cost": l["unit_price"],
                                }))
                                .collect::<Vec<_>>(),
                        }),
                        "Commande fournisseur",
                    ),
                };
                let result = api.post(path, body).await;
                this.update(cx, |this, cx| {
                    this.busy = false;
                    match result {
                        Ok(v) => {
                            let num = v.get("number").and_then(|s| s.as_str()).unwrap_or("");
                            this.status = format!("✓ {doc} {num} enregistré(e)");
                            cx.emit(EditorDone { saved: true });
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

impl EventEmitter<EditorDone> for InvoiceEditor {}

fn total_row(label: &str, value: String, strong: bool) -> gpui::Div {
    div()
        .flex()
        .justify_between()
        .gap_8()
        .child(
            div()
                .text_color(rgb(if strong { c::text() } else { c::muted() }))
                .child(label.to_string()),
        )
        .child(if strong {
            div().text_xl().text_color(rgb(c::ok())).child(value)
        } else {
            div().child(value)
        })
}

impl Render for InvoiceEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (totals, per_line) = self.totals(cx);
        let is_invoice = self.kind == EditorKind::Invoice;
        let is_po = self.kind == EditorKind::PurchaseOrder;

        let mut head = div()
            .flex()
            .gap_2()
            .px_2()
            .text_sm()
            .text_color(rgb(c::muted()));
        head = head
            .child(div().flex_1().min_w(px(0.)).pr_2().child("Produit"))
            .child(div().w(px(70.)).child("Quantité"))
            .child(
                div()
                    .w(px(110.))
                    .child(if is_po { "Prix d'achat" } else { "Prix HT" }),
            )
            .child(div().w(px(100.)).child("Remise FCFA"))
            .child(div().w(px(80.)).child("Taxe"))
            .child(div().w(px(100.)).child("Total"))
            .child(div().w(px(90.)));

        let mut lines_col = div().flex().flex_col().gap_2();
        for (i, row) in self.lines.iter().enumerate() {
            let line = div()
                .flex()
                .gap_2()
                .items_center()
                .p_2()
                .rounded_md()
                .bg(rgb(c::row_a()))
                .child(div().flex_1().min_w(px(0.)).pr_2().child(row.combo.clone()))
                .child(div().w(px(70.)).child(row.qty_input.clone()))
                .child(div().w(px(110.)).child(row.price_input.clone()))
                .child(div().w(px(100.)).child(row.discount_input.clone()))
                .child(
                    div()
                        .w(px(80.))
                        .text_sm()
                        .overflow_hidden()
                        .text_color(rgb(c::muted()))
                        .child(tax_label(row.tax_group)),
                )
                .child(
                    div()
                        .w(px(100.))
                        .child(per_line.get(i).map(|d| money_dec(*d)).unwrap_or_default()),
                )
                .child(
                    button(("del-line", i), "Supprimer", Kind::Danger).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            if this.lines.len() > 1 && i < this.lines.len() {
                                this.lines.remove(i);
                            }
                            cx.notify();
                        }),
                    ),
                );
            lines_col = lines_col.child(line);
        }

        let mut totals_box = card()
            .w(px(380.))
            .child(total_row("Total hors taxes", fcfa(totals.total_ht), false))
            .child(total_row("TVA", fcfa(totals.total_vat), false));
        if self.aib_applies {
            totals_box = totals_box
                .child(total_row("Total TTC", fcfa(totals.total_ttc), false))
                .child(total_row("AIB (retenue)", fcfa(totals.aib), false));
        }
        totals_box = totals_box.child(total_row("Net à payer", fcfa(totals.net_a_payer), true));

        let heading = match self.kind {
            EditorKind::Invoice => "Nouvelle facture",
            EditorKind::Quote => "Nouveau devis",
            EditorKind::PurchaseOrder => "Nouvelle commande fournisseur",
        };

        let mut top = div()
            .flex()
            .gap_6()
            .items_end()
            .child(div().w(px(420.)).child(field(
                if self.kind == EditorKind::PurchaseOrder {
                    "Fournisseur"
                } else {
                    "Client"
                },
                None,
                self.client_combo.clone(),
            )));
        if is_invoice {
            top = top.child(field(
                "AIB (acompte sur impôt, 1 %)",
                Some("Cochez seulement si le client est soumis à l'AIB"),
                button(
                    "aib-toggle",
                    if self.aib_applies {
                        "✓ Oui, appliquer l'AIB"
                    } else {
                        "Non"
                    },
                    if self.aib_applies {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.aib_applies = !this.aib_applies;
                        cx.notify();
                    }),
                ),
            ));
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(title(
                heading,
                Some(if is_po {
                    "1. Choisissez le fournisseur  ·  2. Ajoutez les produits  ·  3. Enregistrez"
                } else {
                    "1. Choisissez le client  ·  2. Ajoutez les produits  ·  3. Enregistrez"
                }),
            ))
            .child(top)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(head)
                    .child(
                        div()
                            .id("invoice-lines")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .child(lines_col),
                    )
                    .child(
                        button("add-line", "+ Ajouter une ligne", Kind::Secondary)
                            .w(px(200.))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| this.add_line(cx)),
                            ),
                    ),
            )
            .child(div().flex().justify_end().child(totals_box))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        button(
                            "save-invoice",
                            if self.busy {
                                "Enregistrement…"
                            } else {
                                "Enregistrer"
                            },
                            Kind::Primary,
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| this.save(cx)),
                        ),
                    )
                    .child(
                        button("cancel-invoice", "Annuler", Kind::Secondary).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_this, _e, _w, cx| cx.emit(EditorDone { saved: false })),
                        ),
                    ),
            )
            .child(status_line(&self.status))
    }
}
