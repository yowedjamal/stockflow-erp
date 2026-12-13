use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, EventEmitter, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, Styled, Subscription, WeakEntity, Window,
};

use crate::api;
use crate::input::{Submit, TextInput};
use crate::ui::{button, c, card, field, friendly_error, status_line, title, Kind};
use best_domain::Session;

/// Emitted on successful login — the root view swaps in the shell.
pub struct LoggedIn {
    pub session: Session,
}

pub struct LoginView {
    login_input: Entity<TextInput>,
    password_input: Entity<TextInput>,
    status: String,
    busy: bool,
    focused_once: bool,
    _subs: Vec<Subscription>,
}

impl LoginView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let login_input = cx.new(|cx| TextInput::new("ex. caissier1", cx));
        let password_input = cx.new(|cx| TextInput::new("Votre mot de passe", cx).masked(true));
        let subs = vec![
            cx.subscribe(&login_input, |this, _e, _s: &Submit, cx| this.do_login(cx)),
            cx.subscribe(&password_input, |this, _e, _s: &Submit, cx| {
                this.do_login(cx)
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
        if self.login_input.read(cx).text.trim().is_empty()
            || self.password_input.read(cx).text.is_empty()
        {
            self.status = "⚠ Remplissez l'identifiant et le mot de passe.".into();
            cx.notify();
            return;
        }
        self.busy = true;
        self.status = String::new();
        cx.notify();
        let login = self.login_input.read(cx).text.clone();
        let password = self.password_input.read(cx).text.clone();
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
            window.focus(&self.login_input.read(cx).focus);
        }
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(c::BG))
            .child(
                card()
                    .w(px(400.))
                    .p_8()
                    .gap_4()
                    .child(title(
                        "Bienvenue",
                        Some("Entrez vos identifiants pour commencer"),
                    ))
                    .child(field("Identifiant", None, self.login_input.clone()))
                    .child(field(
                        "Mot de passe",
                        Some("Appuyez sur Entrée pour vous connecter"),
                        self.password_input.clone(),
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
            )
    }
}
