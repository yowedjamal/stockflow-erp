//! First-run onboarding — 3 guided steps: company profile → data import →
//! DGI registration. Shown once after the first admin login while
//! `company.ifu` is still empty.

use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Element, Entity, EventEmitter, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled,
    WeakEntity, Window,
};
use serde_json::json;

use crate::api::Client;
use crate::fiscal_view::FiscalView;
use crate::import_view::ImportView;
use crate::input::TextInput;
use crate::ui::{button, c, field, status_line, title, Kind};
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
            f_name: cx.new(|cx| TextInput::new("ex. Ets Mensah et Fils", cx)),
            f_ifu: cx.new(|cx| TextInput::new("13 chiffres", cx).numeric(true)),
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
                            this.status = "Fiche enregistrée — passez à l'import".into();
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

impl Render for OnboardingView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut steps = div().flex().gap_3();
        for (i, label) in STEPS.iter().enumerate() {
            let (bg, fg) = if i == self.step {
                (c::ACCENT, c::TEXT)
            } else if i < self.step {
                (c::SECONDARY, c::OK)
            } else {
                (c::SECONDARY, c::MUTED)
            };
            steps = steps.child(
                div()
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(bg))
                    .text_color(rgb(fg))
                    .child(if i < self.step {
                        format!("✓ {label}")
                    } else {
                        label.to_string()
                    }),
            );
        }

        let nav_back = |step: usize, cx: &mut Context<Self>| {
            button("ob-back", "← Retour", Kind::Secondary).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _e, _w, cx| {
                    this.step = step;
                    this.status = String::new();
                    cx.notify();
                }),
            )
        };

        let content = match self.step {
            0 => {
                let regimes = ["Réel normal", "Réel simplifié", "TPS"];
                let current = self.f_regime.read(cx).text.clone();
                let mut chips = div().flex().gap_2();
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
                let col =
                    |a: Vec<gpui::Div>| div().flex().flex_col().gap_3().w(px(380.)).children(a);
                let left = col(vec![
                    field("Nom de l'entreprise *", None, self.f_name.clone()),
                    field(
                        "IFU *",
                        Some("Identifiant fiscal unique, 13 chiffres"),
                        self.f_ifu.clone(),
                    ),
                    field(
                        "RCCM",
                        Some("Numéro du registre du commerce (facultatif)"),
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
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .size_full()
                    .child(
                        div()
                            .id("ob-co")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_4()
                            .child(div().text_color(rgb(c::MUTED)).child(
                                "Ces informations apparaîtront sur vos factures. Les champs marqués * sont obligatoires.",
                            ))
                            .child(div().flex().gap_8().child(left).child(right)),
                    )
                    .child(
                        button("ob-save-co", "Enregistrer et continuer →", Kind::Primary)
                            .w(px(280.))
                            .flex_shrink_0()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| this.save_company(cx)),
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
                    .child(div().text_color(rgb(c::MUTED)).child(
                        "Vous utilisiez déjà un autre logiciel ? Reprenez vos clients et produits en quelques clics. Sinon, passez à l'étape suivante.",
                    ))
                    .child(self.import_view.as_ref().unwrap().clone())
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(nav_back(0, cx))
                            .child(
                                button("ob-next-2", "Continuer →", Kind::Primary).on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.step = 2;
                                        this.status = String::new();
                                        cx.notify();
                                    }),
                                ),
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
                    .child(div().text_color(rgb(c::MUTED)).child(
                        "Cette étape rend vos factures légales auprès de la DGI. Vous pouvez la faire plus tard depuis le menu « Fiscalité ».",
                    ))
                    .child(self.fiscal_view.as_ref().unwrap().clone())
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(nav_back(1, cx))
                            .child(
                                button("ob-finish", "Terminer l'installation ✓", Kind::Primary)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _e, _w, cx| this.finish(cx)),
                                    ),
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
            .bg(rgb(c::BG))
            .text_color(rgb(c::TEXT))
            .child(title("Bienvenue dans best-erp", Some("Quelques minutes pour tout préparer. Vous pourrez modifier ces informations plus tard.")))
            .child(steps)
            .child(div().flex_1().min_h(px(0.)).overflow_hidden().child(content))
            .child(status_line(&self.status))
    }
}
