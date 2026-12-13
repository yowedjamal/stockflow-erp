//! Assistant d'import — onboarding: "de quelle appli venez-vous ?" → source
//! adapter → path → entities → background batch with per-item results.

use gpui::{
    div, px, rgb, white, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, Styled, WeakEntity, Window,
};
use serde_json::json;

use crate::api::Client;
use crate::input::TextInput;
use crate::ui::{field, status_line, title};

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
}

impl ImportView {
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

impl Render for ImportView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let src = self.sources.get(self.source_idx);

        // Step 1 — source picker
        let mut sources_row = div().flex().gap_3();
        for (i, s) in self.sources.iter().enumerate() {
            let active = i == self.source_idx;
            sources_row = sources_row.child(
                div()
                    .id(("src", i))
                    .px_4()
                    .py_3()
                    .rounded_md()
                    .border_1()
                    .border_color(if active { rgb(0x2f81f7) } else { rgb(0x30363d) })
                    .bg(if active { rgb(0x1a2a3d) } else { rgb(0x141a22) })
                    .cursor_pointer()
                    .child(s.label.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            this.source_idx = i;
                            cx.notify();
                        }),
                    ),
            );
        }

        // Step 3 — entity checkboxes
        let mut ents_row = div().flex().gap_3();
        for (i, (_, label)) in ENTITY_LABELS.iter().enumerate() {
            let on = self.entities[i];
            ents_row = ents_row.child(
                div()
                    .id(("ent", i))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(if on { rgb(0x2f81f7) } else { rgb(0x30363d) })
                    .cursor_pointer()
                    .child(label.to_string())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            this.entities[i] = !this.entities[i];
                            cx.notify();
                        }),
                    ),
            );
        }

        let mut items_col = div().flex().flex_col().gap_1();
        for (ent, key, st, err) in self.items.iter().take(200) {
            let color = match st.as_str() {
                "imported" => rgb(0x6fd08c),
                "skipped" => rgb(0x8b949e),
                _ => rgb(0xe06c75),
            };
            items_col = items_col.child(
                div()
                    .flex()
                    .gap_4()
                    .text_sm()
                    .child(div().w(px(140.)).child(ent.clone()))
                    .child(div().w(px(160.)).child(key.clone()))
                    .child(div().w(px(90.)).text_color(color).child(st.clone()))
                    .child(div().text_color(rgb(0x8b949e)).child(err.clone())),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(title(
                "Importer vos données",
                Some(
                    "Reprenez vos clients, fournisseurs et produits depuis votre ancien logiciel.",
                ),
            ))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x8b949e))
                    .child("1. De quelle application venez-vous ?"),
            )
            .child(sources_row)
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x8b949e))
                    .child(src.map(|s| s.hint.clone()).unwrap_or_default()),
            )
            .child(div().w(px(520.)).child(field(
                "Dossier qui contient vos fichiers exportés",
                Some("Cliquez dans le champ puis collez le chemin du dossier (Ctrl+V)."),
                self.path_input.clone(),
            )))
            .child(ents_row)
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .id("dry-run")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(if self.dry_run {
                                rgb(0x2f81f7)
                            } else {
                                rgb(0x30363d)
                            })
                            .cursor_pointer()
                            .child(if self.dry_run {
                                "✓ Test sans rien enregistrer (recommandé)"
                            } else {
                                "Importer pour de vrai"
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    this.dry_run = !this.dry_run;
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .id("start-import")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0x2f81f7))
                            .text_color(white())
                            .cursor_pointer()
                            .child(if self.busy {
                                "Import en cours…"
                            } else {
                                "Lancer l'import"
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    this.start(cx);
                                }),
                            ),
                    ),
            )
            .child(status_line(&self.status))
            .child(div().child(self.batch_stats.clone()))
            .child(items_col)
    }
}
