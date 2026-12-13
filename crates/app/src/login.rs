use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, EventEmitter, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, Styled, Subscription, WeakEntity, Window,
};

use crate::api;
use crate::input::{Submit, TextInput};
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
    _subs: Vec<Subscription>,
}

impl LoginView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let login_input = cx.new(|cx| TextInput::new("Identifiant", cx));
        let password_input = cx.new(|cx| TextInput::new("Mot de passe", cx).masked(true));
        let subs = vec![
            cx.subscribe(&login_input, |this, _e, _s: &Submit, cx| this.do_login(cx)),
            cx.subscribe(&password_input, |this, _e, _s: &Submit, cx| {
                this.do_login(cx)
            }),
        ];
        LoginView {
            login_input,
            password_input,
            status: "Serveur : http://127.0.0.1:8080".into(),
            busy: false,
            _subs: subs,
        }
    }

    fn do_login(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = "Connexion…".into();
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
                            this.status = "Connecté".into();
                            cx.emit(LoggedIn { session });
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

impl EventEmitter<LoggedIn> for LoginView {}

impl Render for LoginView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x0f141a))
            .child(
                div()
                    .w(px(340.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_2xl().text_color(rgb(0xe6e6e6)).child("best-erp"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x8b949e))
                            .child("Connectez-vous pour continuer"),
                    )
                    .child(self.login_input.clone())
                    .child(self.password_input.clone())
                    .child(
                        div()
                            .id("login-submit")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0x2f81f7))
                            .text_color(gpui::white())
                            .cursor_pointer()
                            .child(if self.busy {
                                "Connexion…"
                            } else {
                                "Se connecter"
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    this.do_login(cx);
                                }),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x8b949e))
                            .child(self.status.clone()),
                    ),
            )
    }
}
