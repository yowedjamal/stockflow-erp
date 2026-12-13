//! First-run onboarding — 3 guided steps: company profile → data import →
//! DGI registration. Shown once after the first admin login while
//! `company.ifu` is still empty.

use gpui::{
    div, px, rgb, white, AppContext, AsyncApp, Context, Element, Entity, EventEmitter,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Render,
    StatefulInteractiveElement, Styled, WeakEntity, Window,
};
use serde_json::json;

use crate::api::Client;
use crate::fiscal_view::FiscalView;
use crate::import_view::ImportView;
use crate::input::TextInput;
use best_domain::Session;

/// Emitted when the wizard completes — AppView swaps in the shell.
pub struct OnboardingDone;

const STEPS: [&str; 3] = [
    "1 · Votre entreprise",
    "2 · Reprendre vos données",
    "3 · Enregistrement DGI (e-MCeF)",
];

pub struct OnboardingView {
    client: Client,
    step: usize,
    // step 1 fields
    f_name: Entity<TextInput>,
    f_ifu: Entity<TextInput>,
    f_rccm: Entity<TextInput>,
    f_regime: Entity<TextInput>,
    f_city: Entity<TextInput>,
    f_dept: Entity<TextInput>,
    f_arr: Entity<TextInput>,
    f_qip: Entity<TextInput>,
    f_phone: Entity<TextInput>,
    f_email: Entity<TextInput>,
    f_addr: Entity<TextInput>,
    import_view: Option<Entity<ImportView>>,
    fiscal_view: Option<Entity<FiscalView>>,
    status: String,
}

impl OnboardingView {
    pub fn new(_session: Session, client: Client, cx: &mut Context<Self>) -> Self {
        let view = OnboardingView {
            client,
            step: 0,
            f_name: cx.new(|cx| TextInput::new("Nom commercial / Raison sociale", cx)),
            f_ifu: cx.new(|cx| TextInput::new("IFU (13 chiffres)", cx).numeric(true)),
            f_rccm: cx.new(|cx| TextInput::new("RCCM", cx)),
            f_regime: cx.new(|cx| TextInput::new("Régime fiscal (REEL / TPS / …)", cx)),
            f_city: cx.new(|cx| TextInput::new("Ville / Commune", cx)),
            f_dept: cx.new(|cx| TextInput::new("Département", cx)),
            f_arr: cx.new(|cx| TextInput::new("Arrondissement", cx)),
            f_qip: cx.new(|cx| TextInput::new("QIP", cx)),
            f_phone: cx.new(|cx| TextInput::new("Téléphone", cx)),
            f_email: cx.new(|cx| TextInput::new("Email", cx)),
            f_addr: cx.new(|cx| TextInput::new("Adresse", cx)),
            import_view: None,
            fiscal_view: None,
            status: "Bienvenue — configurons votre installation".into(),
        };
        // Pre-fill from existing company row if any.
        let api = view.client.clone();
        cx.spawn(
            async move |this: WeakEntity<OnboardingView>, cx: &mut AsyncApp| {
                let r = api.get("/company").await;
                this.update(cx, |this, cx| {
                    if let Ok(v) = r {
                        if !v.is_null() {
                            let mut set = |e: &Entity<TextInput>, k: &str| {
                                if let Some(s) = v[k].as_str() {
                                    e.update(cx, |i, _| i.text = s.to_string());
                                }
                            };
                            set(&this.f_name, "name");
                            set(&this.f_ifu, "ifu");
                            set(&this.f_rccm, "rccm");
                            set(&this.f_regime, "tax_regime");
                            set(&this.f_city, "city");
                            set(&this.f_dept, "department");
                            set(&this.f_arr, "arrondissement");
                            set(&this.f_qip, "qip");
                            set(&this.f_phone, "phone");
                            set(&this.f_email, "email");
                            set(&this.f_addr, "address");
                        }
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
        view
    }

    fn save_company(&mut self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        let body = json!({
            "name": self.f_name.read(cx).text,
            "ifu": self.f_ifu.read(cx).text,
            "rccm": self.f_rccm.read(cx).text,
            "tax_regime": self.f_regime.read(cx).text,
            "department": self.f_dept.read(cx).text,
            "city": self.f_city.read(cx).text,
            "arrondissement": self.f_arr.read(cx).text,
            "qip": self.f_qip.read(cx).text,
            "phone": self.f_phone.read(cx).text,
            "email": self.f_email.read(cx).text,
            "address": self.f_addr.read(cx).text,
        });
        self.status = "Enregistrement…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<OnboardingView>, cx: &mut AsyncApp| {
                let r = api.put("/company", body).await;
                this.update(cx, |this, cx| {
                    match r {
                        Ok(_) => {
                            this.step = 1;
                            this.status = "Fiche enregistrée — passez à l'import".into();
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

    fn finish(&mut self, cx: &mut Context<Self>) {
        cx.emit(OnboardingDone);
    }
}

impl EventEmitter<OnboardingDone> for OnboardingView {}

impl Render for OnboardingView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // step header
        let mut steps = div().flex().gap_3();
        for (i, s) in STEPS.iter().enumerate() {
            steps = steps.child(
                div()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(if i == self.step {
                        rgb(0x2f81f7)
                    } else {
                        rgb(0x30363d)
                    })
                    .text_sm()
                    .child(*s),
            );
        }

        let content = match self.step {
            0 => {
                let mut f = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .id("ob-co")
                    .overflow_y_scroll();
                for input in [
                    &self.f_name,
                    &self.f_ifu,
                    &self.f_rccm,
                    &self.f_regime,
                    &self.f_city,
                    &self.f_dept,
                    &self.f_arr,
                    &self.f_qip,
                    &self.f_phone,
                    &self.f_email,
                    &self.f_addr,
                ] {
                    f = f.child(div().w(px(360.)).child(input.clone()));
                }
                f.child(
                    div()
                        .id("ob-save-co")
                        .px_4()
                        .py_2()
                        .rounded_md()
                        .bg(rgb(0x2f81f7))
                        .text_color(white())
                        .cursor_pointer()
                        .w(px(200.))
                        .child("Enregistrer et continuer")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                this.save_company(cx);
                            }),
                        ),
                )
                .into_any()
            }
            1 => {
                if self.import_view.is_none() {
                    self.import_view = Some(cx.new(|cx| ImportView::new(self.client.clone(), cx)));
                }
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .flex_1()
                    .overflow_hidden()
                    .child(self.import_view.as_ref().unwrap().clone())
                    .child(
                        div()
                            .id("ob-next-2")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0x30363d))
                            .cursor_pointer()
                            .w(px(220.))
                            .child("Continuer sans import / Terminé")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    this.step = 2;
                                    cx.notify();
                                }),
                            ),
                    )
                    .into_any()
            }
            _ => {
                if self.fiscal_view.is_none() {
                    self.fiscal_view = Some(cx.new(|cx| FiscalView::new(self.client.clone(), cx)));
                }
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .flex_1()
                    .overflow_hidden()
                    .child(self.fiscal_view.as_ref().unwrap().clone())
                    .child(
                        div()
                            .id("ob-finish")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0x2f81f7))
                            .text_color(white())
                            .cursor_pointer()
                            .w(px(240.))
                            .child("Terminer l'installation")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    this.finish(cx);
                                }),
                            ),
                    )
                    .into_any()
            }
        };

        div()
            .size_full()
            .p_8()
            .flex()
            .flex_col()
            .gap_5()
            .bg(rgb(0x0f141a))
            .text_color(rgb(0xe6e6e6))
            .child(div().text_2xl().child("Installation de best-erp"))
            .child(steps)
            .child(div().flex_1().overflow_hidden().child(content))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x8b949e))
                    .child(self.status.clone()),
            )
    }
}
