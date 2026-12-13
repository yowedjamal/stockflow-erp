//! Fiscalité — e-MCeF settings, connection probe, the 20-test suite and the
//! auto-declaration download. Replaces the legacy ParametreMCF window.

use gpui::{
    div, px, rgb, white, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, Styled, WeakEntity, Window,
};
use serde_json::{json, Value};

use crate::api::Client;
use crate::input::TextInput;

pub struct FiscalView {
    client: Client,
    ifu_input: Entity<TextInput>,
    endpoint_input: Entity<TextInput>,
    token_input: Entity<TextInput>,
    enabled: bool,
    auto_normalize: bool,
    status: String,
    emcf_status: String,
    tests: Vec<(i64, String, String, String)>, // n°, type, status, code
}

fn btn(
    id: &'static str,
    label: impl Into<String>,
    active: bool,
    cx: &mut Context<FiscalView>,
    on: impl Fn(&mut FiscalView, &mut Context<FiscalView>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px_3()
        .py_1p5()
        .rounded_md()
        .bg(if active { rgb(0x2f81f7) } else { rgb(0x30363d) })
        .text_color(white())
        .cursor_pointer()
        .child(label.into())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| on(this, cx)),
        )
}

impl FiscalView {
    pub fn new(client: Client, cx: &mut Context<Self>) -> Self {
        let mut view = FiscalView {
            client,
            ifu_input: cx.new(|cx| TextInput::new("IFU (13 chiffres)", cx)),
            endpoint_input: cx.new(|cx| TextInput::new("https://api.impots.bj/sygmef-emcf", cx)),
            token_input: cx.new(|cx| TextInput::new("Token JWT e-MCeF", cx).masked(true)),
            enabled: false,
            auto_normalize: false,
            status: "Chargement…".into(),
            emcf_status: String::new(),
            tests: Vec::new(),
        };
        view.refresh_all(cx);
        view
    }

    fn refresh_all(&mut self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        cx.spawn(
            async move |this: WeakEntity<FiscalView>, cx: &mut AsyncApp| {
                let settings = api.get("/fiscal/settings").await;
                let tests = api.get("/fiscal/test-suite").await;
                this.update(cx, |this, cx| {
                    if let Ok(s) = settings {
                        this.enabled = s["enabled"].as_bool().unwrap_or(false);
                        this.auto_normalize = s["auto_normalize"].as_bool().unwrap_or(false);
                        this.ifu_input.update(cx, |i, _| {
                            i.text = s["ifu"].as_str().unwrap_or_default().into()
                        });
                        if let Some(ep) = s["endpoint_url"].as_str() {
                            this.endpoint_input.update(cx, |i, _| i.text = ep.into());
                        }
                        this.status = if s["has_token"].as_bool().unwrap_or(false) {
                            format!(
                                "Token configuré (…{})",
                                s["token_tail"].as_str().unwrap_or("")
                            )
                        } else {
                            "Aucun token — configurez IFU + token ci-dessous".into()
                        };
                    }
                    if let Ok(t) = tests {
                        this.tests = t["tests"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .map(|r| {
                                        (
                                            r["test_number"].as_i64().unwrap_or_default(),
                                            r["invoice_type"]
                                                .as_str()
                                                .unwrap_or_default()
                                                .to_string(),
                                            r["status"].as_str().unwrap_or_default().to_string(),
                                            r["code_mecef_dgi"].as_str().unwrap_or("—").to_string(),
                                        )
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        let body = json!({
            "enabled": self.enabled,
            "auto_normalize": self.auto_normalize,
            "ifu": self.ifu_input.read(cx).text,
            "endpoint_url": self.endpoint_input.read(cx).text,
            "api_token": if self.token_input.read(cx).text.is_empty() {
                Value::Null
            } else {
                json!(self.token_input.read(cx).text)
            },
        });
        self.status = "Enregistrement…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<FiscalView>, cx: &mut AsyncApp| {
                let r = api.put("/fiscal/settings", body).await;
                this.update(cx, |this, cx| {
                    this.status = match r {
                        Ok(_) => "Paramètres enregistrés".into(),
                        Err(e) => format!("Erreur : {e}"),
                    };
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn probe(&mut self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        self.emcf_status = "Test en cours…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<FiscalView>, cx: &mut AsyncApp| {
                let r = api.get("/fiscal/status").await;
                this.update(cx, |this, cx| {
                    this.emcf_status = match r {
                        Ok(v) => format!(
                            "e-MCeF OK — IFU {} · NIM {} · token valide jusqu'au {}",
                            v["ifu"].as_str().unwrap_or("?"),
                            v["nim"].as_str().unwrap_or("?"),
                            v["tokenValid"].as_str().unwrap_or("?"),
                        ),
                        Err(e) => format!("Échec : {e}"),
                    };
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn run_tests(&mut self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        self.status = "Suite de tests lancée (20 factures)…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<FiscalView>, cx: &mut AsyncApp| {
                let _ = api.post("/fiscal/test-suite", json!({})).await;
                // Suite runs in background server-side; give it a moment then refresh.
                tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                this.update(cx, |this, cx| this.refresh_all(cx)).ok();
            },
        )
        .detach();
    }

    fn declaration(&mut self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        self.status = "Génération de la déclaration…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<FiscalView>, cx: &mut AsyncApp| {
                let r = api.get_raw("/fiscal/declaration").await;
                this.update(cx, |this, _cx| {
                    this.status = match r {
                        Ok(html) => {
                            let path = std::env::temp_dir().join("auto-declaration-sfe.html");
                            match std::fs::write(&path, html) {
                                Ok(()) => {
                                    #[cfg(target_os = "windows")]
                                    let _ = std::process::Command::new("cmd")
                                        .args(["/C", "start", "", &path.to_string_lossy()])
                                        .spawn();
                                    format!("Déclaration générée : {}", path.display())
                                }
                                Err(e) => format!("Erreur fichier : {e}"),
                            }
                        }
                        Err(e) => format!("Erreur : {e}"),
                    };
                    _cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }
}

impl Render for FiscalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut tests_col = div().flex().flex_col().gap_1();
        for (n, typ, st, code) in &self.tests {
            let color = match st.as_str() {
                "done" => rgb(0x6fd08c),
                "failed" => rgb(0xe06c75),
                _ => rgb(0x8b949e),
            };
            tests_col = tests_col.child(
                div()
                    .flex()
                    .gap_4()
                    .text_sm()
                    .child(div().w(px(60.)).child(format!("#{n}")))
                    .child(div().w(px(60.)).child(typ.clone()))
                    .child(div().w(px(100.)).text_color(color).child(st.clone()))
                    .child(div().child(code.clone())),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().text_xl().child("Fiscalité — e-MCeF"))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_4()
                    .rounded_md()
                    .bg(rgb(0x141a22))
                    .child(div().text_sm().text_color(rgb(0x8b949e)).child(
                        "Enregistrement de votre entreprise auprès de la DGI — gratuit, sans licence.",
                    ))
                    .child(div().w(px(320.)).child(self.ifu_input.clone()))
                    .child(div().w(px(320.)).child(self.endpoint_input.clone()))
                    .child(div().w(px(320.)).child(self.token_input.clone()))
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(btn("tog-enabled",
                                if self.enabled { "Certification : ON" } else { "Certification : OFF" },
                                self.enabled, cx,
                                |this, cx| { this.enabled = !this.enabled; cx.notify(); }))
                            .child(btn("tog-auto",
                                if self.auto_normalize { "Normalisation auto : ON" } else { "Normalisation auto : OFF" },
                                self.auto_normalize, cx,
                                |this, cx| { this.auto_normalize = !this.auto_normalize; cx.notify(); })),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(btn("fiscal-save", "Enregistrer", true, cx, |this, cx| this.save(cx)))
                            .child(btn("fiscal-probe", "Tester la connexion", false, cx, |this, cx| this.probe(cx))),
                    )
                    .child(div().text_sm().text_color(rgb(0x8b949e)).child(self.status.clone()))
                    .child(div().text_sm().text_color(rgb(0x6fd08c)).child(self.emcf_status.clone())),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(btn("run-tests", "Lancer les 20 tests (annexe 2)", false, cx,
                        |this, cx| this.run_tests(cx)))
                    .child(btn("gen-decl", "Générer l'auto-déclaration", false, cx,
                        |this, cx| this.declaration(cx)))
                    .child(btn("refresh-fiscal", "Rafraîchir", false, cx,
                        |this, cx| this.refresh_all(cx))),
            )
            .child(tests_col)
    }
}
