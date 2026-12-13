//! Assistant d'import — onboarding: "de quelle appli venez-vous ?" → source
//! adapter → path → entities → background batch with per-item results.

use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled, WeakEntity, Window,
};
use serde_json::json;

use crate::api::Client;
use crate::input::TextInput;
use crate::ui::{button, c, field, status_line, title, Kind};

struct Source {
    id: String,
    label: String,
    hint: String,
}

const ENTITY_LABELS: [(&str, &str); 4] = [
    ("clients", "Clients"),
    ("suppliers", "Fournisseurs"),
    ("product_families", "Familles produits"),
    ("products", "Produits"),
];

pub struct ImportView {
    client: Client,
    sources: Vec<Source>,
    source_idx: usize,
    path_input: Entity<TextInput>,
    entities: [bool; 4],
    dry_run: bool,
    status: String,
    batch_stats: String,
    items: Vec<(String, String, String, String)>, // entity, key, status, error
    busy: bool,
    embedded: bool,
}

impl ImportView {
    pub fn embedded(mut self) -> Self {
        self.embedded = true;
        self
    }

    pub fn new(client: Client, cx: &mut Context<Self>) -> Self {
        let view = ImportView {
            client,
            sources: Vec::new(),
            source_idx: 0,
            path_input: cx.new(|cx| TextInput::new("ex. C:\\export", cx)),
            entities: [true; 4],
            dry_run: true,
            status: String::new(),
            batch_stats: String::new(),
            items: Vec::new(),
            busy: false,
            embedded: false,
        };
        let api = view.client.clone();
        cx.spawn(
            async move |this: WeakEntity<ImportView>, cx: &mut AsyncApp| {
                let r = api.get("/import/sources").await;
                this.update(cx, |this, cx| {
                    if let Ok(v) = r {
                        this.sources = v["sources"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .map(|s| Source {
                                        id: s["id"].as_str().unwrap_or_default().to_string(),
                                        label: s["label"].as_str().unwrap_or_default().to_string(),
                                        hint: s["hint"].as_str().unwrap_or_default().to_string(),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        this.status = "Choisissez votre application source".into();
                    } else {
                        this.status = crate::ui::friendly_error(&r.err().unwrap());
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
        view
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(src) = self.sources.get(self.source_idx) else {
            return;
        };
        let api = self.client.clone();
        let body = json!({
            "source": src.id,
            "path": self.path_input.read(cx).text,
            "entities": ENTITY_LABELS.iter().enumerate()
                .filter(|(i, _)| self.entities[*i])
                .map(|(_, (id, _))| *id)
                .collect::<Vec<_>>(),
            "dry_run": self.dry_run,
        });
        self.busy = true;
        self.status = "Import en cours…".into();
        self.items.clear();
        cx.notify();
        cx.spawn(async move |this: WeakEntity<ImportView>, cx: &mut AsyncApp| {
             match api.post("/import/batches", body).await {
                 Ok(v) => {
                     let id = v["batch_id"].as_str().unwrap_or_default().to_string();
                     // Poll until finished (short imports finish in <1s; larger
                     // ones keep polling — the "Rafraîchir" button also works).
                     for _ in 0..120 {
                         tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                         let Ok(d) = api.get(&format!("/import/batches/{id}")).await else { continue };
                         let status = d["batch"]["status"].as_str().unwrap_or_default().to_string();
                         let items: Vec<(String, String, String, String)> = d["items"]
                             .as_array()
                             .map(|a| {
                                 a.iter()
                                     .map(|r| {
                                         (
                                             r["entity_type"].as_str().unwrap_or_default().to_string(),
                                             r["source_key"].as_str().unwrap_or_default().to_string(),
                                             r["status"].as_str().unwrap_or_default().to_string(),
                                             r["error"].as_str().unwrap_or_default().to_string(),
                                         )
                                     })
                                     .collect()
                             })
                             .unwrap_or_default();
                         let stats = d["batch"]["stats"].clone();
                         let done = status == "finished";
                         let cont = this.update(cx, |this, cx| {
                             this.items = items;
                             this.batch_stats = format!(
                                 "Batch {} — {} · total {} · importés {} · ignorés {} · erreurs {}",
                                 &id[..8.min(id.len())], status,
                                 stats["total"], stats["imported"], stats["skipped"], stats["errors"],
                             );
                             cx.notify();
                             !done
                         }).unwrap_or(false);
                         if done || !cont {
                             break;
                         }
                     }
                     this.update(cx, |this, cx| {
                         this.busy = false;
                         this.status = "Import terminé".into();
                         cx.notify();
                     }).ok();
                 }
                 Err(e) => {
                     this.update(cx, |this, cx| {
                         this.busy = false;
                         this.status = crate::ui::friendly_error(&e);
                         cx.notify();
                     }).ok();
                 }
             }
         })
         .detach();
    }
}

fn section(n: &str, text: &str) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .w(px(26.))
                .h(px(26.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(c::accent_dim()))
                .text_color(rgb(c::accent()))
                .text_sm()
                .child(n.to_string()),
        )
        .child(div().text_lg().child(text.to_string()))
}

impl Render for ImportView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let src = self.sources.get(self.source_idx);

        let mut sources_row = div().flex().flex_wrap().gap_3();
        for (i, s) in self.sources.iter().enumerate() {
            let active = i == self.source_idx;
            sources_row = sources_row.child(
                div()
                    .id(("src", i))
                    .w(px(300.))
                    .px_4()
                    .py_3()
                    .rounded_lg()
                    .border_2()
                    .border_color(rgb(if active { c::accent() } else { c::border() }))
                    .bg(rgb(if active { c::accent_soft() } else { c::panel() }))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().child(s.label.clone()))
                    .child(div().text_color(rgb(c::accent())).child(if active {
                        "✓"
                    } else {
                        ""
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            this.source_idx = i;
                            cx.notify();
                        }),
                    ),
            );
        }

        let mut ents_row = div().flex().flex_wrap().gap_2();
        for (i, (_, label)) in ENTITY_LABELS.iter().enumerate() {
            let on = self.entities[i];
            ents_row = ents_row.child(
                button(
                    ("ent", i),
                    if on {
                        format!("✓ {label}")
                    } else {
                        label.to_string()
                    },
                    if on { Kind::Primary } else { Kind::Secondary },
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _e, _w, cx| {
                        this.entities[i] = !this.entities[i];
                        cx.notify();
                    }),
                ),
            );
        }

        let mode = div()
            .flex()
            .gap_2()
            .child(
                button(
                    "mode-test",
                    "Essai : vérifier sans rien enregistrer",
                    if self.dry_run {
                        Kind::Primary
                    } else {
                        Kind::Secondary
                    },
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.dry_run = true;
                        cx.notify();
                    }),
                ),
            )
            .child(
                button(
                    "mode-real",
                    "Import réel",
                    if self.dry_run {
                        Kind::Secondary
                    } else {
                        Kind::Primary
                    },
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        this.dry_run = false;
                        cx.notify();
                    }),
                ),
            );

        let mut items_col = div().flex().flex_col().gap_1();
        for (ent, key, st, err) in self.items.iter().take(200) {
            let (color, label) = match st.as_str() {
                "imported" => (c::ok(), "Importé"),
                "skipped" => (c::muted(), "Ignoré (existe déjà)"),
                _ => (c::danger(), "Erreur"),
            };
            items_col = items_col.child(
                div()
                    .flex()
                    .gap_4()
                    .text_sm()
                    .child(div().w(px(140.)).child(ent.clone()))
                    .child(div().w(px(180.)).child(key.clone()))
                    .child(div().w(px(180.)).text_color(rgb(color)).child(label))
                    .child(div().text_color(rgb(c::muted())).child(err.clone())),
            );
        }

        let mut body = div()
            .id("import-scroll")
            .size_full()
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_5();
        if !self.embedded {
            body = body.child(title(
                "Importer vos données",
                Some(
                    "Reprenez vos clients, fournisseurs et produits depuis votre ancien logiciel.",
                ),
            ));
        }
        body.child(section("1", "De quelle application venez-vous ?"))
            .child(sources_row)
            .child(
                div()
                    .text_color(rgb(c::muted()))
                    .child(src.map(|s| s.hint.clone()).unwrap_or_default()),
            )
            .child(section("2", "Où sont vos fichiers exportés ?"))
            .child(div().w(px(560.)).child(field(
                "Dossier",
                Some("Cliquez dans le champ, puis collez le chemin du dossier (Ctrl+V)."),
                self.path_input.clone(),
            )))
            .child(section("3", "Que voulez-vous reprendre ?"))
            .child(ents_row)
            .child(section("4", "Essai ou import réel ?"))
            .child(mode)
            .child(
                button(
                    "start-import",
                    if self.busy {
                        "Import en cours…"
                    } else {
                        "Lancer"
                    },
                    Kind::Primary,
                )
                .w(px(220.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| this.start(cx)),
                ),
            )
            .child(status_line(&self.status))
            .child(div().child(self.batch_stats.clone()))
            .child(items_col)
    }
}
