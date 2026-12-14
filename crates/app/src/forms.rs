//! Create forms — client and product. Emitted Saved → parent refreshes grid.

use gpui::{
    div, rgb, AppContext, AsyncApp, Context, Entity, EventEmitter, IntoElement, ParentElement,
    Render, Styled, Subscription, WeakEntity, Window,
};
use serde_json::{json, Map, Value};

use crate::api::Client;
use crate::input::{Submit, TextInput};
use crate::ui::{button, c, card, field, friendly_error, status_line, tax_label, title, Kind};
use best_domain::TaxGroup;

pub struct Saved;
pub struct Cancelled;

#[derive(Clone, Copy, PartialEq)]
pub enum FormKind {
    Client,
    Product,
    Supplier,
}

const TAX_GROUPS: [TaxGroup; 5] = [
    TaxGroup::A,
    TaxGroup::B,
    TaxGroup::C,
    TaxGroup::D,
    TaxGroup::E,
];

pub struct CreateForm {
    kind: FormKind,
    client: Client,
    name: Entity<TextInput>,
    extra1: Entity<TextInput>,
    extra2: Entity<TextInput>,
    extra3: Entity<TextInput>,
    kind_private: bool,
    tax_idx: usize,
    editing_id: Option<String>,
    orig_number: String,
    status: String,
    busy: bool,
    focused_once: bool,
    _subs: Vec<Subscription>,
}

impl CreateForm {
    pub fn new(kind: FormKind, client: Client, cx: &mut Context<Self>) -> Self {
        let is_client = kind == FormKind::Client;
        let is_supplier = kind == FormKind::Supplier;
        let name = cx.new(|cx| {
            TextInput::new(
                match kind {
                    FormKind::Client => "ex. Boutique Mensah",
                    FormKind::Supplier => "ex. SICA Céréales",
                    FormKind::Product => "ex. Sac de riz 25 kg",
                },
                cx,
            )
        });
        let extra1 = cx.new(|cx| {
            let t = TextInput::new(
                match kind {
                    FormKind::Client => "13 chiffres (facultatif)",
                    FormKind::Supplier => "ex. 97 00 00 00",
                    FormKind::Product => "ex. RIZ-25",
                },
                cx,
            );
            if is_client {
                t.digits(13)
            } else {
                t
            }
        });
        let extra2 = cx.new(|cx| {
            let t = TextInput::new(
                match kind {
                    FormKind::Client => "ex. 97 00 00 00",
                    FormKind::Supplier => "ex. contact@fournisseur.bj",
                    FormKind::Product => "ex. 15000",
                },
                cx,
            );
            t.numeric(!is_client && !is_supplier)
        });
        let extra3 = cx.new(|cx| {
            TextInput::new(
                if is_supplier {
                    "ex. Cotonou, zone portuaire"
                } else {
                    "ex. contact@exemple.com"
                },
                cx,
            )
        });
        let subs = [&name, &extra1, &extra2, &extra3]
            .into_iter()
            .map(|e| cx.subscribe(e, |this, _e, _s: &Submit, cx| this.save(cx)))
            .collect();
        CreateForm {
            kind,
            client,
            name,
            extra1,
            extra2,
            extra3,
            kind_private: true,
            tax_idx: 1,
            editing_id: None,
            orig_number: String::new(),
            status: String::new(),
            busy: false,
            focused_once: false,
            _subs: subs,
        }
    }

    /// Prefill the form from an existing list row → "Modifier" mode (PUT).
    pub fn edit(
        kind: FormKind,
        client: Client,
        row: &Map<String, Value>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(kind, client, cx);
        let s = |k: &str| {
            row.get(k)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        this.editing_id = row.get("id").and_then(|v| v.as_str()).map(String::from);
        this.name.update(cx, |i, cx| i.set_text(s("name"), cx));
        match kind {
            FormKind::Client => {
                this.extra1.update(cx, |i, cx| i.set_text(s("ifu"), cx));
                this.extra2.update(cx, |i, cx| i.set_text(s("phone"), cx));
                this.extra3.update(cx, |i, cx| i.set_text(s("email"), cx));
                this.kind_private = s("kind") != "public";
                this.orig_number = s("number");
            }
            FormKind::Supplier => {
                this.extra1.update(cx, |i, cx| i.set_text(s("phone"), cx));
                this.extra2.update(cx, |i, cx| i.set_text(s("email"), cx));
                this.extra3.update(cx, |i, cx| i.set_text(s("address"), cx));
            }
            FormKind::Product => {
                this.extra1
                    .update(cx, |i, cx| i.set_text(s("reference"), cx));
                this.extra2
                    .update(cx, |i, cx| i.set_text(s("sale_price"), cx));
                if let Some(ix) = TAX_GROUPS
                    .iter()
                    .position(|g| format!("{g:?}") == s("tax_group"))
                {
                    this.tax_idx = ix;
                }
            }
        }
        this
    }

    fn fail(&mut self, msg: &str, cx: &mut Context<Self>) {
        self.status = format!("⚠ {msg}");
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let name = self.name.read(cx).text.trim().to_string();
        let f1 = self.extra1.read(cx).text.trim().to_string();
        let f2 = self.extra2.read(cx).text.trim().to_string();
        let f3 = self.extra3.read(cx).text.trim().to_string();
        let body = match self.kind {
            FormKind::Client => {
                if name.is_empty() {
                    return self.fail("Indiquez le nom du client.", cx);
                }
                if !f1.is_empty() && !(f1.len() == 13 && f1.chars().all(|c| c.is_ascii_digit())) {
                    return self.fail("L'IFU doit contenir exactement 13 chiffres.", cx);
                }
                if !f3.is_empty() && !f3.contains('@') {
                    return self.fail("L'adresse email n'est pas valide.", cx);
                }
                json!({
                    "number": if self.editing_id.is_some() {
                        self.orig_number.clone()
                    } else {
                        format!("CL-{}", &uuid::Uuid::new_v4().to_string()[..8])
                    },
                    "kind": if self.kind_private { "private" } else { "public" },
                    "name": name,
                    "ifu": opt(f1),
                    "phone": opt(f2),
                    "email": opt(f3),
                })
            }
            FormKind::Supplier => {
                if name.is_empty() {
                    return self.fail("Indiquez le nom du fournisseur.", cx);
                }
                json!({
                    "name": name,
                    "phone": opt(f1),
                    "email": opt(f2),
                    "address": opt(f3),
                })
            }
            FormKind::Product => {
                if f1.is_empty() {
                    return self.fail(
                        "Indiquez une référence (un code court pour retrouver le produit).",
                        cx,
                    );
                }
                if name.is_empty() {
                    return self.fail("Indiquez le nom du produit.", cx);
                }
                let Ok(price) = f2.parse::<f64>() else {
                    return self.fail("Indiquez le prix de vente (chiffres uniquement).", cx);
                };
                json!({
                    "reference": f1,
                    "name": name,
                    "family_id": null,
                    "sale_price": price,
                    "tax_group": format!("{:?}", TAX_GROUPS[self.tax_idx]),
                })
            }
        };
        self.busy = true;
        self.status = "Enregistrement en cours…".into();
        cx.notify();
        let api = self.client.clone();
        let base = match self.kind {
            FormKind::Client => "/clients",
            FormKind::Supplier => "/suppliers",
            FormKind::Product => "/products",
        };
        let editing_id = self.editing_id.clone();
        cx.spawn(
            async move |this: WeakEntity<CreateForm>, cx: &mut AsyncApp| {
                let r = match &editing_id {
                    Some(id) => api.put(&format!("{base}/{id}"), body).await,
                    None => api.post(base, body).await,
                };
                this.update(cx, |this, cx| {
                    this.busy = false;
                    match r {
                        Ok(_) => cx.emit(Saved),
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

fn opt(s: String) -> Option<String> {
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

impl EventEmitter<Saved> for CreateForm {}
impl EventEmitter<Cancelled> for CreateForm {}

fn choice(
    id: (&'static str, usize),
    label: &str,
    selected: bool,
) -> gpui_component::button::Button {
    button(
        id,
        if selected {
            format!("● {label}")
        } else {
            format!("○ {label}")
        },
        if selected {
            Kind::Primary
        } else {
            Kind::Secondary
        },
    )
}

impl Render for CreateForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused_once {
            self.focused_once = true;
            self.name.update(cx, |i, cx| i.request_focus(cx));
        }
        let is_client = self.kind == FormKind::Client;
        let is_supplier = self.kind == FormKind::Supplier;
        let mut form = card().flex_1().gap_4().child(title(
            match (self.editing_id.is_some(), self.kind) {
                (true, FormKind::Client) => "Modifier le client",
                (true, FormKind::Supplier) => "Modifier le fournisseur",
                (true, FormKind::Product) => "Modifier le produit",
                (false, FormKind::Client) => "Nouveau client",
                (false, FormKind::Supplier) => "Nouveau fournisseur",
                (false, FormKind::Product) => "Nouveau produit",
            },
            Some(
                "Les champs marqués * sont obligatoires. Touche Tab pour passer au champ suivant.",
            ),
        ));
        form = form.child(field(
            match self.kind {
                FormKind::Client => "Nom du client *",
                FormKind::Supplier => "Nom du fournisseur *",
                FormKind::Product => "Nom du produit *",
            },
            None,
            self.name.clone(),
        ));
        if is_supplier {
            form = form
                .child(field("Téléphone", None, self.extra1.clone()))
                .child(field("Email", None, self.extra2.clone()))
                .child(field(
                    "Adresse",
                    Some("Utile pour les bons de commande"),
                    self.extra3.clone(),
                ));
        } else if is_client {
            form = form
                .child(field(
                    "IFU",
                    Some("Numéro d'identification fiscale. Nécessaire pour une facture à une entreprise."),
                    self.extra1.clone(),
                ))
                .child(field("Téléphone", None, self.extra2.clone()))
                .child(field("Email", None, self.extra3.clone()))
                .child(field(
                    "Type de client",
                    Some("Public = administration ou organisme public"),
                    div()
                        .flex()
                        .gap_2()
                        .child(choice(("kind", 0), "Privé", self.kind_private).on_click(cx.listener(|this, _e, _w, cx| {
                                this.kind_private = true;
                                cx.notify();
                            }),
                        ))
                        .child(choice(("kind", 1), "Public", !self.kind_private).on_click(cx.listener(|this, _e, _w, cx| {
                                this.kind_private = false;
                                cx.notify();
                            }),
                        )),
                ));
        } else {
            let mut groups = div().flex().flex_wrap().gap_2();
            for (i, g) in TAX_GROUPS.iter().enumerate() {
                groups = groups.child(
                    choice(("tax", i), tax_label(*g), self.tax_idx == i).on_click(cx.listener(
                        move |this, _e, _w, cx| {
                            this.tax_idx = i;
                            cx.notify();
                        },
                    )),
                );
            }
            form = form
                .child(field(
                    "Référence *",
                    Some("Un code court et unique, par exemple RIZ-25"),
                    self.extra1.clone(),
                ))
                .child(field(
                    "Prix de vente hors taxes (FCFA) *",
                    None,
                    self.extra2.clone(),
                ))
                .child(field(
                    "Taxe applicable",
                    Some("Dans le doute, gardez « B · TVA 18 % »"),
                    groups,
                ));
        }
        form.child(
            div()
                .flex()
                .gap_3()
                .child(
                    button(
                        "form-save",
                        if self.busy {
                            "Enregistrement…"
                        } else {
                            "Enregistrer"
                        },
                        Kind::Primary,
                    )
                    .on_click(cx.listener(|this, _e, _w, cx| this.save(cx))),
                )
                .child(
                    button("form-cancel", "Annuler", Kind::Secondary)
                        .on_click(cx.listener(|_this, _e, _w, cx| cx.emit(Cancelled))),
                ),
        )
        .child(status_line(&self.status))
        .text_color(rgb(c::text()))
    }
}
