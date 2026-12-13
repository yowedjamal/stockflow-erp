use gpui::{
    div, px, rgb, App, AppContext, Application, AsyncApp, Bounds, Context, Entity, IntoElement,
    ParentElement, Render, Size, Styled, Subscription, TitlebarOptions, WeakEntity, Window,
    WindowBounds, WindowOptions,
};

mod api;
mod doc_browser;
mod fiscal_view;
mod forms;
mod import_view;
mod input;
mod invoice;
mod login;
mod onboarding;
mod shell;
mod till_view;

use api::Client;
use login::{LoggedIn, LoginView};
use onboarding::{OnboardingDone, OnboardingView};
use shell::ShellView;

/// Root view — login → (onboarding if first run) → shell.
struct AppView {
    login: Entity<LoginView>,
    onboarding: Option<Entity<OnboardingView>>,
    shell: Option<Entity<ShellView>>,
    _subs: Vec<Subscription>,
}

impl AppView {
    fn new(cx: &mut Context<Self>) -> Self {
        let login = cx.new(LoginView::new);
        let sub = cx.subscribe(&login, |this, _e, ev: &LoggedIn, cx| {
            this.enter_app(ev.session.clone(), cx);
        });
        AppView {
            login,
            onboarding: None,
            shell: None,
            _subs: vec![sub],
        }
    }

    fn enter_app(&mut self, session: best_domain::Session, cx: &mut Context<Self>) {
        let client = Client::new(session.token.clone());
        cx.spawn(async move |this: WeakEntity<AppView>, cx: &mut AsyncApp| {
            let status = client.get("/setup/status").await;
            this.update(cx, |this, cx| {
                let needs = status
                    .ok()
                    .and_then(|v| v["needs_onboarding"].as_bool())
                    .unwrap_or(false);
                if needs {
                    let s2 = session.clone();
                    let ob = cx.new(|cx| OnboardingView::new(s2.clone(), client, cx));
                    let sub = cx.subscribe(&ob, move |this, _e, _d: &OnboardingDone, cx| {
                        this.shell = Some(cx.new(|cx| ShellView::new(s2.clone(), cx)));
                        this.onboarding = None;
                        cx.notify();
                    });
                    this._subs.push(sub);
                    this.onboarding = Some(ob);
                } else {
                    this.shell = Some(cx.new(|cx| ShellView::new(session.clone(), cx)));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for AppView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div().size_full().bg(rgb(0x0f141a));
        if let Some(shell) = &self.shell {
            root = root.child(shell.clone());
        } else if let Some(ob) = &self.onboarding {
            root = root.child(ob.clone());
        } else {
            root = root.child(self.login.clone());
        }
        root
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, Size::new(px(1100.), px(700.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("best-erp".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(AppView::new),
        )
        .unwrap();
        cx.activate(true);
    });
}
