use gpui::{
    div, linear_color_stop, linear_gradient, px, rgb, AppContext, AsyncApp, Context, Entity,
    EventEmitter, Focusable, InteractiveElement, IntoElement, MouseButton, ParentElement, Render,
    Styled, Subscription, WeakEntity, Window,
};
use gpui_component::input::{Input, InputEvent, InputState};

use crate::api;
use crate::brand;
use crate::ui::{button, c, field, friendly_error, status_line, title, Kind};
use best_domain::Session;

/// Emitted on successful login — the root view swaps in the shell.
pub struct LoggedIn {
    pub session: Session,
}

pub struct LoginView {
    login_input: Entity<InputState>,
    password_input: Entity<InputState>,
    status: String,
    busy: bool,
    focused_once: bool,
    _subs: Vec<Subscription>,
}

impl LoginView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let login_input = cx.new(|cx| InputState::new(window, cx).placeholder("ex. caissier1"));
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Votre mot de passe")
                .masked(true)
        });
        let subs = vec![
            cx.subscribe(&login_input, |this, _e, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.do_login(cx);
                }
            }),
            cx.subscribe(&password_input, |this, _e, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.do_login(cx);
                }
            }),
        ];
        LoginView {
            login_input,
            password_input,
            status: String::new(),
            busy: false,
            focused_once: false,
            _subs: subs,
        }
    }

    fn do_login(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let login = self.login_input.read(cx).value().to_string();
        let password = self.password_input.read(cx).value().to_string();
        if login.trim().is_empty() || password.is_empty() {
            self.status = "⚠ Remplissez l'identifiant et le mot de passe.".into();
            cx.notify();
            return;
        }
        self.busy = true;
        self.status = String::new();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<LoginView>, cx: &mut AsyncApp| {
                let result = api::login(login, password).await;
                this.update(cx, |this, cx| {
                    this.busy = false;
                    match result {
                        Ok(session) => {
                            this.status = "✓ Connecté".into();
                            cx.emit(LoggedIn { session });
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

impl EventEmitter<LoggedIn> for LoginView {}

impl Render for LoginView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused_once {
            self.focused_once = true;
            window.focus(&self.login_input.read(cx).focus_handle(cx));
        }
        let hero =
            div()
                .flex_1()
                .h_full()
                .p_12()
                .flex()
                .flex_col()
                .justify_between()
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
                        .child(brand::mark_inverse(52.))
                        .child(div().text_3xl().child(brand::APP_NAME)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .text_size(px(40.))
                                .child(div().child("Votre commerce,"))
                                .child(div().child("simplement.")),
                        )
                        .child(div().text_lg().text_color(gpui::rgba(0xffffffcc)).child(
                            "Factures certifiées, caisse, stock et clients au même endroit.",
                        )),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(gpui::rgba(0xffffff99))
                        .child("Gratuit, sans limite d'utilisateurs."),
                );

        let form = div()
            .w(px(520.))
            .h_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(c::bg()))
            .text_color(rgb(c::text()))
            .child(
                div()
                    .w(px(360.))
                    .flex()
                    .flex_col()
                    .gap_5()
                    .child(title("Bon retour", Some("Connectez-vous pour continuer")))
                    .child(field(
                        "Identifiant",
                        None,
                        Input::new(&self.login_input).w_full(),
                    ))
                    .child(field(
                        "Mot de passe",
                        Some("Appuyez sur Entrée pour vous connecter"),
                        Input::new(&self.password_input).w_full(),
                    ))
                    .child(
                        button(
                            "login-submit",
                            if self.busy {
                                "Connexion en cours…"
                            } else {
                                "Se connecter"
                            },
                            Kind::Primary,
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| this.do_login(cx)),
                        ),
                    )
                    .child(status_line(&self.status)),
            );

        div().size_full().flex().child(hero).child(form)
    }
}
