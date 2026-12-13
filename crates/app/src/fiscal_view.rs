//! Fiscalité — e-MCeF settings, connection probe, the 20-test suite and the
//! auto-declaration download. Replaces the legacy ParametreMCF window.

use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, Styled, WeakEntity, Window,
};
use serde_json::{json, Value};

use crate::api::Client;
use crate::input::TextInput;
use crate::ui::{field, status_line, title};

pub struct FiscalView {
    client: Client,
    ifu_input: Entity<TextInput>,
    endpoint_input: Entity<TextInput>,
    token_input: Entity<TextInput>,
    enabled: bool,
    auto_normalize: bool,
    embedded: bool,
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
        .bg(if active {
            rgb(crate::ui::c::accent())
        } else {
            rgb(crate::ui::c::secondary())
        })
        .text_color(rgb(if active {
            0xffffff
        } else {
            crate::ui::c::text()
        }))
        .cursor_pointer()
        .child(label.into())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| on(this, cx)),
        )
}

impl FiscalView {
    pub fn embedded(mut self) -> Self {
        self.embedded = true;
        self
    }

    pub fn new(client: Client, cx: &mut Context<Self>) -> Self {
        let mut view = FiscalView {
            client,
            ifu_input: cx.new(|cx| TextInput::new("13 chiffres", cx).digits(13)),
            endpoint_input: cx.new(|cx| TextInput::new("https://api.impots.bj/sygmef-emcf", cx)),
            token_input: cx
                .new(|cx| TextInput::new("Collez ici la clé reçue de la DGI", cx).masked(true)),
            enabled: false,
            auto_normalize: false,
            embedded: false,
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
                            "Aucune clé enregistrée. Renseignez l'IFU et la clé d'accès ci-dessous."
                                .into()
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
                        Err(e) => crate::ui::friendly_error(&e),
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
                            "✓ Connexion réussie — IFU {} · machine {} · clé valable jusqu'au {}",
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
                                Err(e) => format!("⚠ Impossible d'enregistrer le fichier : {e}"),
                            }
                        }
                        Err(e) => crate::ui::friendly_error(&e),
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
                "done" => rgb(crate::ui::c::ok()),
                "failed" => rgb(crate::ui::c::danger()),
                _ => rgb(crate::ui::c::muted()),
            };
            let st_fr = match st.as_str() {
                "done" => "Réussi",
                "failed" => "Échec",
                "running" => "En cours",
                _ => "En attente",
            };
            tests_col = tests_col.child(
                div()
                    .flex()
                    .gap_4()
                    .child(div().w(px(60.)).child(format!("#{n}")))
                    .child(div().w(px(60.)).child(typ.clone()))
                    .child(div().w(px(100.)).text_color(color).child(st_fr))
                    .child(div().child(code.clone())),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .children((!self.embedded).then(|| title("Fiscalité — factures certifiées DGI", Some("Obligatoire pour émettre des factures légales au Bénin. Gratuit, sans licence."))))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_4()
                    .rounded_md()
                    .bg(rgb(crate::ui::c::row_a()))
                    .child(div().w(px(480.)).child(field(
                        "IFU de l'entreprise",
                        Some("13 chiffres, identique à celui de votre fiche entreprise"),
                        self.ifu_input.clone(),
                    )))
                    .child(div().w(px(480.)).child(field(
                        "Adresse du serveur DGI",
                        Some("Gardez l'adresse proposée, sauf indication contraire de la DGI"),
                        self.endpoint_input.clone(),
                    )))
                    .child(div().w(px(480.)).child(field(
                        "Clé d'accès (token)",
                        Some("Reçue de la DGI à l'enregistrement. Elle est stockée de façon sécurisée et n'est plus jamais affichée en entier."),
                        self.token_input.clone(),
                    )))
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(btn("tog-enabled",
                                if self.enabled { "✓ Certification DGI activée" } else { "Certification DGI désactivée" },
                                self.enabled, cx,
                                |this, cx| { this.enabled = !this.enabled; cx.notify(); }))
                            .child(btn("tog-auto",
                                if self.auto_normalize { "✓ Certifier chaque facture automatiquement" } else { "Certification manuelle (bouton sur la facture)" },
                                self.auto_normalize, cx,
                                |this, cx| { this.auto_normalize = !this.auto_normalize; cx.notify(); })),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(btn("fiscal-save", "Enregistrer", true, cx, |this, cx| this.save(cx)))
                            .child(btn("fiscal-probe", "Vérifier ma clé d'accès", false, cx, |this, cx| this.probe(cx))),
                    )
                    .child(status_line(&self.status))
                    .child(div().text_color(rgb(crate::ui::c::ok())).child(self.emcf_status.clone())),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(btn("run-tests", "Lancer les 20 tests obligatoires", false, cx,
                        |this, cx| this.run_tests(cx)))
                    .child(btn("gen-decl", "Préparer le dossier d'auto-déclaration", false, cx,
                        |this, cx| this.declaration(cx)))
                    .child(btn("refresh-fiscal", "Actualiser", false, cx,
                        |this, cx| this.refresh_all(cx))),
            )
            .child(tests_col)
    }
}
