//! Create forms — client and product. Emitted Saved → parent refreshes grid.

use gpui::{
    div, px, rgb, white, AppContext, AsyncApp, Context, Entity, EventEmitter, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, Styled, WeakEntity, Window,
};
use serde_json::json;

use crate::api::Client;
use crate::input::TextInput;
use best_domain::TaxGroup;

pub struct Saved;

#[derive(Clone, Copy, PartialEq)]
pub enum FormKind {
    Client,
    Product,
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
    // shared field pool — only the relevant ones are rendered
    name: Entity<TextInput>,
    extra1: Entity<TextInput>,
    extra2: Entity<TextInput>,
    extra3: Entity<TextInput>,
    kind_private: bool, // client: private/public
    tax_idx: usize,     // product: tax group
    status: String,
    busy: bool,
}

impl CreateForm {
    pub fn new(kind: FormKind, client: Client, cx: &mut Context<Self>) -> Self {
        let (e1, e2, e3) = match kind {
            FormKind::Client => ("IFU", "Téléphone", "Email"),
            FormKind::Product => ("Référence", "Prix de vente", ""),
        };
        let mut extra2 = cx.new(|cx| TextInput::new(e2, cx));
        let extra3 = cx.new(|cx| TextInput::new(e3, cx));
        if kind == FormKind::Product {
            extra2 = cx.new(|cx| TextInput::new(e2, cx).numeric(true));
        }
        CreateForm {
            kind,
            client,
            name: cx.new(|cx| {
                TextInput::new(
                    if kind == FormKind::Client {
                        "Nom"
                    } else {
                        "Désignation"
                    },
                    cx,
                )
            }),
            extra1: cx.new(|cx| TextInput::new(e1, cx)),
            extra2,
            extra3,
            kind_private: true,
            tax_idx: 1, // groupe B par défaut
            status: String::new(),
            busy: false,
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = "Enregistrement…".into();
        cx.notify();
        let api = self.client.clone();
        let body = match self.kind {
            FormKind::Client => {
                let name = self.name.read(cx).text.clone();
                json!({
                    "number": format!("CL-{}", &uuid::Uuid::new_v4().to_string()[..8]),
                    "kind": if self.kind_private { "private" } else { "public" },
                    "name": name,
                    "ifu": opt(self.extra1.read(cx).text.clone()),
                    "phone": opt(self.extra2.read(cx).text.clone()),
                    "email": opt(self.extra3.read(cx).text.clone()),
                })
            }
            FormKind::Product => json!({
                "reference": self.extra1.read(cx).text,
                "name": self.name.read(cx).text,
                "family_id": null,
                "sale_price": self.extra2.read(cx).text.parse::<f64>().unwrap_or_default(),
                "tax_group": format!("{:?}", TAX_GROUPS[self.tax_idx]),
            }),
        };
        let path = match self.kind {
            FormKind::Client => "/clients",
            FormKind::Product => "/products",
        };
        cx.spawn(
            async move |this: WeakEntity<CreateForm>, cx: &mut AsyncApp| {
                let r = api.post(path, body).await;
                this.update(cx, |this, cx| {
                    this.busy = false;
                    match r {
                        Ok(_) => {
                            this.status = "Enregistré".into();
                            cx.emit(Saved);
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
}

fn opt(s: String) -> Option<String> {
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

impl EventEmitter<Saved> for CreateForm {}

impl Render for CreateForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match self.kind {
            FormKind::Client => "Nouveau client",
            FormKind::Product => "Nouveau produit",
        };
        let mut form = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .rounded_md()
            .bg(rgb(0x141a22))
            .child(div().text_lg().child(title));
        form = form.child(div().w(px(300.)).child(self.name.clone()));
        form = form.child(div().w(px(300.)).child(self.extra1.clone()));
        form = form.child(div().w(px(300.)).child(self.extra2.clone()));
        if self.kind == FormKind::Client {
            form = form.child(div().w(px(300.)).child(self.extra3.clone()));
            form = form.child(
                div()
                    .id("client-kind")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(if self.kind_private {
                        rgb(0x2f81f7)
                    } else {
                        rgb(0x7b4dd6)
                    })
                    .cursor_pointer()
                    .w(px(140.))
                    .child(if self.kind_private {
                        "Privé"
                    } else {
                        "Public (IFU)"
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            this.kind_private = !this.kind_private;
                            cx.notify();
                        }),
                    ),
            );
        } else {
            let tg = TAX_GROUPS[self.tax_idx];
            form = form.child(
                div()
                    .id("tax-group")
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(0x30363d))
                    .cursor_pointer()
                    .w(px(180.))
                    .child(format!("Groupe d'impôt : {:?}", tg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            this.tax_idx = (this.tax_idx + 1) % TAX_GROUPS.len();
                            cx.notify();
                        }),
                    ),
            );
        }
        form.child(
            div()
                .id("form-save")
                .px_4()
                .py_2()
                .rounded_md()
                .bg(rgb(0x2f81f7))
                .text_color(white())
                .cursor_pointer()
                .w(px(130.))
                .child(if self.busy { "…" } else { "Enregistrer" })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| this.save(cx)),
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
