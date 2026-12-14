use gpui::{
    div, px, rgb, App, AppContext, Application, AsyncApp, Bounds, Context, Entity, IntoElement,
    ParentElement, Render, Size, Styled, Subscription, TitlebarOptions, WeakEntity, Window,
    WindowBounds, WindowOptions,
};

use gpui_component::Root;

mod api;
mod audit_view;
mod brand;
mod combo;
mod dashboard_view;
mod doc_browser;
mod finance_view;
mod fiscal_view;
mod forms;
mod grid;
mod icons;
mod import_view;
mod input;
mod invoice;
mod login;
mod onboarding;
mod purchases_view;
mod roles_view;
mod shell;
mod till_view;
mod ui;
mod users_view;

use api::Client;
use login::{LoggedIn, LoginView};
use onboarding::{OnboardingDone, OnboardingView};
use shell::{LoggedOut, ShellView};

/// Root view — login → (onboarding if first run) → shell.
struct AppView {
    login: Entity<LoginView>,
    onboarding: Option<Entity<OnboardingView>>,
    shell: Option<Entity<ShellView>>,
    _subs: Vec<Subscription>,
}

impl AppView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let login = cx.new(|cx| LoginView::new(window, cx));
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

    fn open_shell(&mut self, session: best_domain::Session, cx: &mut Context<Self>) {
        let shell = cx.new(|cx| ShellView::new(session, cx));
        let sub = cx.subscribe(&shell, |this, _e, _l: &LoggedOut, cx| {
            this.shell = None;
            this.onboarding = None;
            // InputState needs a Window; fetch it from the app handle.
            if let Some(wh) = cx.windows().first().copied() {
                this.login = wh
                    .update(cx, |_, window, cx| cx.new(|cx| LoginView::new(window, cx)))
                    .unwrap_or_else(|_| this.login.clone());
            }
            let sub = cx.subscribe(&this.login, |this, _e, ev: &LoggedIn, cx| {
                this.enter_app(ev.session.clone(), cx);
            });
            this._subs.push(sub);
            cx.notify();
        });
        self._subs.push(sub);
        self.shell = Some(shell);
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
                        this.open_shell(s2.clone(), cx);
                        this.onboarding = None;
                        cx.notify();
                    });
                    this._subs.push(sub);
                    this.onboarding = Some(ob);
                } else {
                    this.open_shell(session.clone(), cx);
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
        let mut root = div()
            .size_full()
            .bg(rgb(ui::c::bg()))
            .text_color(rgb(ui::c::text()))
            .text_size(px(16.));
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
    ui::c::load_pref();
    Application::new()
        .with_assets(icons::Assets)
        .run(|cx: &mut App| {
            gpui_component::init(cx);
            ui::sync_lib_theme(cx);
            let bounds = Bounds::centered(None, Size::new(px(1100.), px(700.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Maximized(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some(brand::APP_NAME.into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        let view: gpui::AnyView = cx.new(|cx| AppView::new(window, cx)).into();
                        Root::new(view, window, cx)
                    })
                },
            )
            .unwrap();
            cx.activate(true);
        });
}
