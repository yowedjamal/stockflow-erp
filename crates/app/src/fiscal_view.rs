//! Fiscalité — e-MCeF in three guided cards: ① votre clé d'accès, ② les 20
//! tests obligatoires, ③ le dossier d'auto-déclaration. Replaces the legacy
//! ParametreMCF window; every DGI error is translated to plain French.

use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, WeakEntity, Window,
};
use serde_json::{json, Value};

use crate::api::Client;
use crate::input::TextInput;
use crate::ui::{badge, button, c, card, field, friendly_error, status_line, title, Kind};

pub struct FiscalView {
    client: Client,
    ifu_input: Entity<TextInput>,
    endpoint_input: Entity<TextInput>,
    token_input: Entity<TextInput>,
    enabled: bool,
    auto_normalize: bool,
    environment: String, // "dev" | "prod"
    has_dev_token: bool,
    has_prod_token: bool,
    declaration_sent: bool,
    embedded: bool,
    status: String,
    status_detail: String,
    emcf_status: String,
    emcf_detail: String,
    tests: Vec<(i64, String, String, String)>, // n°, type, status, code
    journal: Vec<(String, String, String, String)>, // date, facture, statut, détail
    busy: bool,
}

const DEV_URL: &str = "https://developper.impots.bj/sygmef-emcf";
const PROD_URL: &str = "https://api.impots.bj/sygmef-emcf";

/// DGI errors arrive as raw HTTP/JSON — turn them into one useful sentence.
fn dgi_error(e: &anyhow::Error) -> String {
    let s = e.to_string().to_lowercase();
    if s.contains("nbf") || s.contains("not valid") || s.contains("expired") {
        return "⚠ La DGI refuse cette clé : elle n'est pas encore active (vérifiez sa date de début) ou elle a expiré. Demandez une clé de test à jour à la DGI.".into();
    }
    if s.contains("401") || s.contains("403") || s.contains("unauthorized") {
        return "⚠ Clé d'accès refusée par la DGI. Vérifiez que vous avez collé la bonne clé (environnement TEST ou production ?).".into();
    }
    if s.contains("timeout") || s.contains("connect") || s.contains("dns") {
        return "⚠ Impossible de joindre les serveurs de la DGI. Vérifiez la connexion internet et l'adresse du serveur.".into();
    }
    if s.contains("no token") || s.contains("not configured") {
        return "⚠ Enregistrez d'abord votre IFU et votre clé d'accès (étape 1).".into();
    }
    friendly_error(e)
}

/// The DGI answers `tokenValid` with a date, not a boolean — it is the end of
/// the key's validity period. `serverDateTime` tells us "now" on their side.
enum Validity {
    Valid(Option<String>),
    Expired(String),
    Rejected,
}

fn fr_date(s: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(s)
        .map(|d| d.format("%d/%m/%Y").to_string())
        .unwrap_or_else(|_| s.to_string())
}

fn token_validity(v: &Value) -> Validity {
    let tv = &v["tokenValid"];
    if tv.as_bool() == Some(true) {
        return Validity::Valid(None);
    }
    let Some(raw) = tv.as_str() else {
        return Validity::Rejected;
    };
    let now = v["serverDateTime"]
        .as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&chrono::Utc))
        .unwrap_or_else(chrono::Utc::now);
    let Some(at) = chrono::DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|d| d.with_timezone(&chrono::Utc))
    else {
        return if raw == "true" {
            Validity::Valid(None)
        } else {
            Validity::Rejected
        };
    };
    if at > now {
        Validity::Valid(Some(fr_date(raw)))
    } else {
        Validity::Expired(fr_date(raw))
    }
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
            environment: "dev".into(),
            has_dev_token: false,
            has_prod_token: false,
            declaration_sent: false,
            embedded: false,
            status: String::new(),
            status_detail: String::new(),
            emcf_status: String::new(),
            emcf_detail: String::new(),
            tests: Vec::new(),
            journal: Vec::new(),
            busy: false,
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
                let journal = api.get("/fiscal/journal").await;
                this.update(cx, |this, cx| {
                    if let Ok(s) = settings {
                        this.enabled = s["enabled"].as_bool().unwrap_or(false);
                        this.auto_normalize = s["auto_normalize"].as_bool().unwrap_or(false);
                        this.environment = s["environment"].as_str().unwrap_or("dev").to_string();
                        this.has_dev_token = s["has_dev_token"].as_bool().unwrap_or(false);
                        this.has_prod_token = s["has_prod_token"].as_bool().unwrap_or(false);
                        this.declaration_sent = s["declaration_sent"].as_bool().unwrap_or(false);
                        this.ifu_input.update(cx, |i, cx| {
                            i.set_text(s["ifu"].as_str().unwrap_or_default(), cx)
                        });
                        if let Some(ep) = s["endpoint_url"].as_str() {
                            this.endpoint_input.update(cx, |i, cx| i.set_text(ep, cx));
                        }
                        if s["has_token"].as_bool().unwrap_or(false) {
                            this.status = format!(
                                "Clé enregistrée (…{}). Vous pouvez la vérifier à l'étape 1.",
                                s["token_tail"].as_str().unwrap_or("")
                            );
                        }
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
                    if let Ok(j) = journal {
                        this.journal = j["journal"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .map(|r| {
                                        let detail = r["error"]
                                            .as_str()
                                            .or_else(|| r["certificate_ref"].as_str())
                                            .unwrap_or("—")
                                            .to_string();
                                        (
                                            r["at"].as_str().unwrap_or_default().to_string(),
                                            r["invoice"].as_str().unwrap_or("—").to_string(),
                                            r["status"].as_str().unwrap_or_default().to_string(),
                                            detail,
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
        let ifu = self.ifu_input.read(cx).text.trim().to_string();
        if !ifu.is_empty() && ifu.len() != 13 {
            self.status = "⚠ L'IFU doit contenir exactement 13 chiffres.".into();
            cx.notify();
            return;
        }
        let api = self.client.clone();
        let body = json!({
            "enabled": self.enabled,
            "auto_normalize": self.auto_normalize,
            "environment": self.environment,
            "ifu": ifu,
            "endpoint_url": self.endpoint_input.read(cx).text,
            "api_token": if self.token_input.read(cx).text.is_empty() {
                Value::Null
            } else {
                json!(self.token_input.read(cx).text)
            },
        });
        self.busy = true;
        self.status = "Enregistrement…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<FiscalView>, cx: &mut AsyncApp| {
                let r = api.put("/fiscal/settings", body).await;
                this.update(cx, |this, cx| {
                    this.busy = false;
                    match r {
                        Ok(_) => {
                            this.status = "✓ Paramètres enregistrés.".into();
                            this.status_detail.clear();
                        }
                        Err(e) => {
                            this.status_detail = format!("Détail : {e:#}");
                            this.status = friendly_error(&e);
                        }
                    }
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
        self.emcf_detail.clear();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<FiscalView>, cx: &mut AsyncApp| {
                let r = api.get("/fiscal/status").await;
                this.update(cx, |this, cx| {
                    match r {
                        Ok(v) => {
                            this.emcf_detail = format!("Réponse DGI : {v}");
                            let ifu = v["ifu"].as_str().unwrap_or("?");
                            let nim = v["nim"].as_str().unwrap_or("?");
                            this.emcf_status = match token_validity(&v) {
                                Validity::Valid(until) => {
                                    let suffix = until
                                        .map(|d| format!(" jusqu'au {d}"))
                                        .unwrap_or_default();
                                    format!("✓ Clé valide{suffix} — IFU {ifu} · machine {nim}")
                                }
                                Validity::Expired(at) => {
                                    format!("⚠ La clé a expiré le {at}. Demandez-en une nouvelle à la DGI.")
                                }
                                Validity::Rejected => {
                                    "⚠ La DGI rejette cette clé. Vérifiez que c'est bien la clé de l'environnement TEST.".into()
                                }
                            };
                        }
                        Err(e) => {
                            this.emcf_detail = format!("Détail : {e:#}");
                            this.emcf_status = dgi_error(&e);
                        }
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn run_tests(&mut self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        self.status =
            "Suite lancée : 20 factures de test envoyées à la DGI (environ 1 min)…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<FiscalView>, cx: &mut AsyncApp| {
                let r = api.post("/fiscal/test-suite", json!({})).await;
                if let Err(e) = r {
                    this.update(cx, |this, cx| {
                        this.status_detail = format!("Détail : {e:#}");
                        this.status = dgi_error(&e);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
                // Suite runs in background server-side; refresh progressively.
                // gpui's executor is not tokio — use its own timer.
                for _ in 0..10 {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(6))
                        .await;
                    let done = this
                        .update(cx, |this, cx| {
                            this.refresh_all(cx);
                            this.tests
                                .iter()
                                .all(|(_, _, s, _)| s == "done" || s == "failed")
                        })
                        .unwrap_or(false);
                    if done {
                        break;
                    }
                }
            },
        )
        .detach();
    }

    /// Switch between the DGI developer portal (test keys, the 20 mandatory
    /// test invoices) and production (the definitive key, live account).
    fn set_env(&mut self, env: &'static str, cx: &mut Context<Self>) {
        if self.environment == env {
            return;
        }
        self.environment = env.into();
        let url = if env == "prod" { PROD_URL } else { DEV_URL };
        self.endpoint_input.update(cx, |i, cx| i.set_text(url, cx));
        self.status = format!(
            "Environnement « {} » — enregistrez pour appliquer.",
            if env == "prod" {
                "PRODUCTION"
            } else {
                "TEST / développeur"
            }
        );
        cx.notify();
    }

    /// The dossier was generated and sent to the DGI — persist that milestone.
    fn mark_declaration(&mut self, sent: bool, cx: &mut Context<Self>) {
        self.declaration_sent = sent;
        let api = self.client.clone();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<FiscalView>, cx: &mut AsyncApp| {
                let r = api
                    .put("/fiscal/settings", json!({"declaration_sent": sent}))
                    .await;
                this.update(cx, |this, cx| {
                    if let Err(e) = r {
                        this.status = friendly_error(&e);
                        cx.notify();
                    }
                })
                .ok();
            },
        )
        .detach();
    }

    fn declaration(&mut self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        self.status = "Génération du dossier…".into();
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
                                    "✓ Dossier généré et ouvert dans le navigateur. Imprimez-le et envoyez-le à la DGI.".into()
                                }
                                Err(e) => format!("⚠ Impossible d'enregistrer le fichier : {e}"),
                            }
                        }
                        Err(e) => friendly_error(&e),
                    };
                    _cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }
}

/// Numbered section header inside a card.
fn step(n: &str, t: &str, hint: &str) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .w(px(30.))
                .h(px(30.))
                .rounded_full()
                .bg(rgb(c::accent()))
                .text_color(gpui::white())
                .flex()
                .items_center()
                .justify_center()
                .child(n.to_string()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(div().text_lg().child(t.to_string()))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(c::muted()))
                        .child(hint.to_string()),
                ),
        )
}

fn toggle(
    id: &'static str,
    label: impl Into<String>,
    hint: &'static str,
    active: bool,
    cx: &mut Context<FiscalView>,
    on: impl Fn(&mut FiscalView, &mut Context<FiscalView>) + 'static,
) -> impl IntoElement {
    let label: String = label.into();
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_3()
        .cursor_pointer()
        .child(
            div()
                .w(px(20.))
                .h(px(20.))
                .rounded_md()
                .border_1()
                .border_color(rgb(if active { c::accent() } else { c::border() }))
                .bg(rgb(if active { c::accent() } else { c::panel() }))
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(gpui::white())
                .child(if active { "✓" } else { "" }),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(label)
                .child(div().text_sm().text_color(rgb(c::muted())).child(hint)),
        )
        .on_click(cx.listener(move |this, _e, _w, cx| on(this, cx)))
}

impl Render for FiscalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_prod = self.environment == "prod";

        // ---- card 1 : environnement + clé d'accès ----
        let card1 = card()
            .child(step(
                "1",
                "Environnement et clé d'accès DGI",
                "D'abord la clé TEST du portail développeur ; la clé PRODUCTION arrive après la déclaration.",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .flex_wrap()
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(c::muted()))
                            .child("Environnement :"),
                    )
                    .child(
                        button(
                            "env-dev",
                            "TEST · portail développeur",
                            if is_prod { Kind::Secondary } else { Kind::Primary },
                        )
                        .on_click(cx.listener(|this, _e, _w, cx| this.set_env("dev", cx)),
                        ),
                    )
                    .child(
                        button(
                            "env-prod",
                            "PRODUCTION · compte live",
                            if is_prod { Kind::Primary } else { Kind::Secondary },
                        )
                        .on_click(cx.listener(|this, _e, _w, cx| this.set_env("prod", cx)),
                        ),
                    )
                    .child(
                        div().text_sm().text_color(rgb(c::muted())).child(
                            if is_prod {
                                "Les factures partent sur le serveur réel de la DGI."
                            } else {
                                "Serveur de test — rien n'a de valeur légale."
                            },
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .flex_wrap()
                    .child(div().flex_1().min_w(px(240.)).child(field(
                        "IFU de l'entreprise",
                        Some("13 chiffres — le même que sur la fiche entreprise"),
                        self.ifu_input.clone(),
                    )))
                    .child(div().flex_1().min_w(px(320.)).child(field(
                        "Adresse du serveur DGI",
                        Some(if is_prod {
                            "Serveur de production. Ne changez que sur consigne de la DGI."
                        } else {
                            "Serveur de test (portail développeur). Pré-rempli automatiquement."
                        }),
                        self.endpoint_input.clone(),
                    )))
                    .child(div().flex_1().min_w(px(320.)).child(field(
                        if is_prod {
                            "Clé PRODUCTION (définitive)"
                        } else {
                            "Clé TEST (portail développeur)"
                        },
                        Some("Reçue de la DGI. Stockée de façon sécurisée, jamais réaffichée en entier."),
                        self.token_input.clone(),
                    ))),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .flex_wrap()
                    .child(toggle(
                        "tog-enabled",
                        "Activer la certification DGI",
                        "À cocher quand votre clé est valide — débloque le bouton « Certifier » sur les factures.",
                        self.enabled,
                        cx,
                        |this, cx| {
                            this.enabled = !this.enabled;
                            cx.notify();
                        },
                    ))
                    .child(toggle(
                        "tog-auto",
                        "Certifier chaque facture automatiquement",
                        "Si décoché, vous cliquez « Certifier » vous-même sur chaque facture.",
                        self.auto_normalize,
                        cx,
                        |this, cx| {
                            this.auto_normalize = !this.auto_normalize;
                            cx.notify();
                        },
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        button(
                            "fiscal-save",
                            if self.busy {
                                "Enregistrement…"
                            } else {
                                "Enregistrer"
                            },
                            Kind::Primary,
                        )
                        .on_click(cx.listener(|this, _e, _w, cx| this.save(cx)),
                        ),
                    )
                    .child(
                        button("fiscal-probe", "Vérifier ma clé d'accès", Kind::Secondary)
                            .on_click(cx.listener(|this, _e, _w, cx| this.probe(cx)),
                            ),
                    ),
            )
            .child(div().text_color(rgb(if self.emcf_status.starts_with('✓') {
                c::ok()
            } else if self.emcf_status.starts_with('⚠') {
                c::danger()
            } else {
                c::muted()
            }))
            .child(self.emcf_status.clone()))
            .children((!self.emcf_detail.is_empty()).then(|| {
                div()
                    .text_xs()
                    .text_color(rgb(c::muted()))
                    .child(self.emcf_detail.clone())
            }));

        // ---- card 2 : tests ----
        let done = self.tests.iter().filter(|(_, _, s, _)| s == "done").count();
        let mut tests_col = div().flex().flex_col().gap_1();
        for (n, typ, st, code) in &self.tests {
            let color = match st.as_str() {
                "done" => rgb(c::ok()),
                "failed" => rgb(c::danger()),
                _ => rgb(c::muted()),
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
                    .child(div().w(px(50.)).child(format!("#{n}")))
                    .child(div().w(px(60.)).child(typ.clone()))
                    .child(div().w(px(100.)).text_color(color).child(st_fr))
                    .child(div().child(code.clone())),
            );
        }
        let card2 = card()
            .child(step(
                "2",
                "Les 20 tests obligatoires",
                "La DGI demande 20 factures de test réussies avant de vous délivrer l'accès définitif.",
            ))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .child(
                        button("run-tests", "Lancer les 20 tests", Kind::Primary)
                            .on_click(cx.listener(|this, _e, _w, cx| this.run_tests(cx)),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(c::muted()))
                            .child(if self.tests.is_empty() {
                                "Aucun test lancé.".to_string()
                            } else {
                                format!("{} / {} réussis", done, self.tests.len())
                            }),
                    ),
            )
            .child(tests_col);

        // ---- card 3 : dossier ----
        let card3 = card()
            .child(step(
                "3",
                "Votre dossier d'auto-déclaration",
                "Un document pré-rempli est généré : imprimez-le et envoyez-le à la DGI pour obtenir l'accès définitif.",
            ))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        button("gen-decl", "Préparer le dossier", Kind::Primary).on_click(cx.listener(|this, _e, _w, cx| this.declaration(cx)),
                        ),
                    )
                    .child(
                        button("refresh-fiscal", "Actualiser", Kind::Secondary).on_click(cx.listener(|this, _e, _w, cx| this.refresh_all(cx)),
                        ),
                    ),
            )
            .child(toggle(
                "decl-sent",
                "J'ai envoyé le dossier à la DGI",
                "Cochez une fois le dossier transmis — l'app retient que vous attendez la clé définitive.",
                self.declaration_sent,
                cx,
                |this, cx| {
                    let next = !this.declaration_sent;
                    this.mark_declaration(next, cx);
                },
            ));

        // ---- card 4 : journal des échanges ----
        let mut journal_col = div().flex().flex_col().gap_1();
        if self.journal.is_empty() {
            journal_col = journal_col.child(
                div()
                    .text_sm()
                    .text_color(rgb(c::muted()))
                    .child("Aucun échange avec la DGI pour l'instant."),
            );
        }
        for (at, inv, st, detail) in &self.journal {
            let (st_fr, color) = match st.as_str() {
                "done" => ("Certifiée", rgb(c::ok())),
                "failed" => ("Échec", rgb(c::danger())),
                "cancelled" => ("Annulée", rgb(c::muted())),
                "skipped" => ("Ignorée", rgb(c::muted())),
                _ => ("En cours", rgb(c::muted())),
            };
            let detail_color = if st == "failed" {
                c::danger()
            } else {
                c::muted()
            };
            journal_col = journal_col.child(
                div()
                    .flex()
                    .gap_4()
                    .child(div().w(px(140.)).child(at.clone()))
                    .child(div().w(px(110.)).child(inv.clone()))
                    .child(div().w(px(90.)).text_color(color).child(st_fr))
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .text_color(rgb(detail_color))
                            .child(detail.clone()),
                    ),
            );
        }
        let card4 = card()
            .child(step(
                "4",
                "Journal des échanges DGI",
                "Chaque demande de certification : réussie, échouée ou annulée — avec la raison exacte.",
            ))
            .child(journal_col);

        let mut root = div()
            .id("fiscal-scroll")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4();
        if !self.embedded {
            let live = is_prod && self.has_prod_token;
            let chips = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(badge(
                    if is_prod { "PRODUCTION" } else { "MODE TEST" },
                    Kind::Primary,
                ))
                .child(badge(
                    &format!(
                        "Clé test : {}",
                        if self.has_dev_token {
                            "configurée"
                        } else {
                            "absente"
                        }
                    ),
                    if self.has_dev_token {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                ))
                .child(badge(
                    &format!(
                        "Clé production : {}",
                        if self.has_prod_token {
                            "configurée"
                        } else {
                            "absente"
                        }
                    ),
                    if self.has_prod_token {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                ))
                .child(badge(
                    &format!("Tests DGI : {done}/20"),
                    if done >= 20 {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                ))
                .child(badge(
                    if self.declaration_sent {
                        "Déclaration envoyée à la DGI"
                    } else {
                        "Déclaration non envoyée"
                    },
                    if self.declaration_sent {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                ))
                .child(badge(
                    if live {
                        "Compte live"
                    } else {
                        "Pas de compte live"
                    },
                    if live { Kind::Primary } else { Kind::Secondary },
                ));
            root = root.child(title(
                "Fiscalité — factures certifiées DGI",
                Some("Obligatoire pour émettre des factures légales au Bénin. Suivez les 3 étapes dans l'ordre."),
            ))
            .child(chips);
        }
        root.child(card1)
            .children(if self.embedded {
                vec![]
            } else {
                vec![card2, card3, card4]
            })
            .child(status_line(&self.status))
            .children((!self.status_detail.is_empty()).then(|| {
                div()
                    .text_xs()
                    .text_color(rgb(c::muted()))
                    .child(self.status_detail.clone())
            }))
    }
}
