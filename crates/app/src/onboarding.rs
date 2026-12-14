//! First-run onboarding — 3 guided steps: company profile → data import →
//! DGI registration. Shown once after the first admin login while
//! `company.ifu` is still empty.

use gpui::{
    div, linear_color_stop, linear_gradient, px, rgb, rgba, AppContext, AsyncApp, Context, Element,
    Entity, EventEmitter, InteractiveElement, IntoElement, MouseButton, ParentElement, Render,
    StatefulInteractiveElement, Styled, WeakEntity, Window,
};
use serde_json::json;

use crate::api::Client;
use crate::brand;
use crate::fiscal_view::FiscalView;
use crate::import_view::ImportView;
use crate::input::TextInput;
use crate::ui::{button, c, field, status_line, Kind};
use best_domain::Session;

/// Emitted when the wizard completes — AppView swaps in the shell.
pub struct OnboardingDone;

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
            f_name: cx.new(|cx| TextInput::new("ex. Ets Mensah et Fils", cx)),
            f_ifu: cx.new(|cx| TextInput::new("13 chiffres", cx).digits(13)),
            f_rccm: cx.new(|cx| TextInput::new("ex. RB/COT/21 B 1234", cx)),
            f_regime: cx.new(|cx| TextInput::new("", cx)),
            f_city: cx.new(|cx| TextInput::new("ex. Cotonou", cx)),
            f_dept: cx.new(|cx| TextInput::new("ex. Littoral", cx)),
            f_arr: cx.new(|cx| TextInput::new("ex. 3e arrondissement", cx)),
            f_qip: cx.new(|cx| TextInput::new("Quartier / îlot (facultatif)", cx)),
            f_phone: cx.new(|cx| TextInput::new("ex. 97 00 00 00", cx)),
            f_email: cx.new(|cx| TextInput::new("ex. contact@entreprise.bj", cx)),
            f_addr: cx.new(|cx| TextInput::new("ex. Rue 123, Haie Vive", cx)),
            import_view: None,
            fiscal_view: None,
            status: String::new(),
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
        let ifu = self.f_ifu.read(cx).text.trim().to_string();
        if self.f_name.read(cx).text.trim().is_empty() {
            self.status = "⚠ Indiquez le nom de votre entreprise.".into();
            cx.notify();
            return;
        }
        if ifu.len() != 13 || !ifu.chars().all(|c| c.is_ascii_digit()) {
            self.status = "⚠ L'IFU doit contenir exactement 13 chiffres (il figure sur votre attestation d'immatriculation).".into();
            cx.notify();
            return;
        }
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
        self.status = "Enregistrement en cours…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<OnboardingView>, cx: &mut AsyncApp| {
                let r = api.put("/company", body).await;
                this.update(cx, |this, cx| {
                    match r {
                        Ok(_) => {
                            this.step = 1;
                            this.status = String::new();
                        }
                        Err(e) => this.status = crate::ui::friendly_error(&e),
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

const STEP_INFO: [(&str, &str); 3] = [
    ("Votre entreprise", "Les informations de vos factures"),
    ("Vos données", "Reprendre un ancien logiciel"),
    ("Facturation légale", "Certification DGI (e-MCeF)"),
];

impl OnboardingView {
    fn go(&mut self, step: usize, cx: &mut Context<Self>) {
        self.step = step;
        self.status = String::new();
        cx.notify();
    }

    fn rail(&self) -> gpui::Div {
        let mut rail = div()
            .w(px(340.))
            .h_full()
            .flex_shrink_0()
            .p_8()
            .flex()
            .flex_col()
            .gap_8()
            .bg(linear_gradient(
                160.,
                linear_color_stop(rgb(0x2563eb), 0.),
                linear_color_stop(rgb(0x0b1b52), 1.),
            ))
            .text_color(gpui::white())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(brand::mark_inverse(48.))
                    .child(div().text_2xl().child(brand::APP_NAME)),
            )
            .child(
                div()
                    .text_xl()
                    .child("Configurons votre espace en quelques minutes."),
            );
        let mut steps = div().flex().flex_col();
        for (i, (name, sub)) in STEP_INFO.iter().enumerate() {
            let done = i < self.step;
            let current = i == self.step;
            let circle = div()
                .w(px(34.))
                .h(px(34.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .bg(if done || current {
                    gpui::white()
                } else {
                    rgba(0xffffff2e).into()
                })
                .text_color(if done || current {
                    rgb(0x1d4ed8)
                } else {
                    rgba(0xffffffcc)
                })
                .child(if done {
                    "✓".to_string()
                } else {
                    (i + 1).to_string()
                });
            let mut left = div().flex().flex_col().items_center().child(circle);
            if i + 1 < STEP_INFO.len() {
                left = left.child(div().w(px(2.)).h(px(34.)).my_1().bg(if done {
                    gpui::white()
                } else {
                    rgba(0xffffff40).into()
                }));
            }
            steps = steps.child(
                div().flex().gap_4().child(left).child(
                    div()
                        .pt_1()
                        .child(
                            div()
                                .text_color(if current || done {
                                    gpui::white()
                                } else {
                                    rgba(0xffffffb3).into()
                                })
                                .child(name.to_string()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgba(0xffffffa6))
                                .child(sub.to_string()),
                        ),
                ),
            );
        }
        rail = rail.child(steps).child(div().flex_1()).child(
            div()
                .text_sm()
                .text_color(rgba(0xffffff99))
                .child(brand::TAGLINE),
        );
        rail
    }
}

impl Render for OnboardingView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let optional = self.step > 0;
        let (heading, sub) = match self.step {
            0 => ("Parlons de votre entreprise", "Ces informations apparaîtront sur vos factures. Les champs marqués * sont obligatoires."),
            1 => ("Reprendre vos données", "Vous utilisiez déjà un autre logiciel ? Récupérez vos clients et produits en quelques clics."),
            _ => ("Facturation légale", "Rend vos factures conformes auprès de la DGI. Vous pourrez le faire plus tard depuis le menu « Fiscalité »."),
        };

        let body: gpui::AnyElement = match self.step {
            0 => {
                let regimes = ["Réel normal", "Réel simplifié", "TPS"];
                let current = self.f_regime.read(cx).text.clone();
                let mut chips = div().flex().flex_wrap().gap_2();
                for (i, r) in regimes.iter().enumerate() {
                    let sel = current == *r;
                    chips = chips.child(
                        button(
                            ("regime", i),
                            if sel {
                                format!("● {r}")
                            } else {
                                format!("○ {r}")
                            },
                            if sel { Kind::Primary } else { Kind::Secondary },
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _e, _w, cx| {
                                this.f_regime.update(cx, |t, cx| t.set_text(regimes[i], cx));
                            }),
                        ),
                    );
                }
                let col = |a: Vec<gpui::Div>| {
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .flex_1()
                        .min_w(px(0.))
                        .children(a)
                };
                let left = col(vec![
                    field("Nom de l'entreprise *", None, self.f_name.clone()),
                    field(
                        "IFU *",
                        Some("Identifiant fiscal unique, 13 chiffres"),
                        self.f_ifu.clone(),
                    ),
                    field(
                        "RCCM",
                        Some("Registre du commerce (facultatif)"),
                        self.f_rccm.clone(),
                    ),
                    field(
                        "Régime fiscal",
                        Some("Dans le doute, demandez à votre comptable"),
                        chips,
                    ),
                ]);
                let right = col(vec![
                    field("Adresse", None, self.f_addr.clone()),
                    field("Ville / commune", None, self.f_city.clone()),
                    field("Département", None, self.f_dept.clone()),
                    field("Arrondissement", None, self.f_arr.clone()),
                    field("Quartier / QIP", None, self.f_qip.clone()),
                    field("Téléphone", None, self.f_phone.clone()),
                    field("Email", None, self.f_email.clone()),
                ]);
                div().flex().gap_8().child(left).child(right).into_any()
            }
            1 => {
                if self.import_view.is_none() {
                    self.import_view =
                        Some(cx.new(|cx| ImportView::new(self.client.clone(), cx).embedded()));
                }
                div()
                    .size_full()
                    .child(self.import_view.as_ref().unwrap().clone())
                    .into_any()
            }
            _ => {
                if self.fiscal_view.is_none() {
                    self.fiscal_view =
                        Some(cx.new(|cx| FiscalView::new(self.client.clone(), cx).embedded()));
                }
                div()
                    .size_full()
                    .child(self.fiscal_view.as_ref().unwrap().clone())
                    .into_any()
            }
        };

        let mut footer = div().flex().items_center().gap_3();
        if self.step > 0 {
            let back = self.step - 1;
            footer = footer.child(
                button("ob-back", "← Retour", Kind::Secondary).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _e, _w, cx| this.go(back, cx)),
                ),
            );
        }
        footer = match self.step {
            0 => footer.child(
                button("ob-save-co", "Enregistrer et continuer  →", Kind::Primary).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| this.save_company(cx)),
                ),
            ),
            1 => footer
                .child(
                    button("ob-skip-1", "Passer cette étape", Kind::Secondary).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| this.go(2, cx)),
                    ),
                )
                .child(
                    button("ob-next-1", "Continuer  →", Kind::Primary).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| this.go(2, cx)),
                    ),
                ),
            _ => footer
                .child(
                    button("ob-later", "Plus tard", Kind::Secondary).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| this.finish(cx)),
                    ),
                )
                .child(
                    button("ob-finish", "Terminer  ✓", Kind::Primary).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| this.finish(cx)),
                    ),
                ),
        };
        footer = footer.child(
            div()
                .flex_1()
                .min_w(px(0.))
                .child(status_line(&self.status)),
        );

        let mut head = div()
            .flex()
            .items_center()
            .gap_3()
            .child(div().text_3xl().child(heading));
        if optional {
            head = head.child(
                div()
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(rgb(c::accent_dim()))
                    .text_color(rgb(c::accent()))
                    .text_sm()
                    .child("Facultatif"),
            );
        }

        div()
            .size_full()
            .flex()
            .bg(rgb(c::bg()))
            .text_color(rgb(c::text()))
            .child(self.rail())
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_5()
                    .px_10()
                    .py_8()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(head)
                            .child(div().text_color(rgb(c::muted())).child(sub)),
                    )
                    .child(
                        div()
                            .id("ob-scroll")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .child(
                        div()
                            .pt_4()
                            .border_t_1()
                            .border_color(rgb(c::border()))
                            .child(footer),
                    ),
            )
    }
}
