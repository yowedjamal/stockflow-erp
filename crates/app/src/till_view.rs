//! Caisse — till session open/close with gap report (was OP_CAISSE + ETAT_ClotCA).

use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled, WeakEntity, Window,
};
use serde_json::json;

use crate::api::Client;
use crate::input::TextInput;
use crate::ui::{button, c, card, cell_text, field, money, status_line, title, Kind};

struct Till {
    id: String,
    label: String,
}

pub struct TillView {
    client: Client,
    tills: Vec<Till>,
    till_idx: usize,
    session: Option<(String, String)>, // (id, opened_at)
    amount_input: Entity<TextInput>,
    status: String,
    gap_report: String,
}

impl TillView {
    pub fn new(client: Client, cx: &mut Context<Self>) -> Self {
        let view = TillView {
            client,
            tills: Vec::new(),
            till_idx: 0,
            session: None,
            amount_input: cx.new(|cx| TextInput::new("ex. 10000", cx).numeric(true)),
            status: "Chargement…".into(),
            gap_report: String::new(),
        };
        view.refresh(cx);
        view
    }

    fn refresh(&self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        cx.spawn(async move |this: WeakEntity<TillView>, cx: &mut AsyncApp| {
            let tills = api.get("/tills").await;
            let sess = api.get("/till-sessions/current").await;
            this.update(cx, |this, cx| {
                if let Ok(v) = tills {
                    this.tills = v
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|t| {
                            Some(Till {
                                id: t["id"].as_str()?.to_string(),
                                label: format!("{} — {}", t["code"].as_str()?, t["name"].as_str()?),
                            })
                        })
                        .collect();
                }
                this.session = match sess {
                    Ok(v) if !v.is_null() => Some((
                        v["id"].as_str().unwrap_or_default().to_string(),
                        v["opened_at"].as_str().unwrap_or_default().to_string(),
                    )),
                    _ => None,
                };
                this.status = if this.tills.is_empty() {
                    "⚠ Aucune caisse n'est configurée. Demandez à l'administrateur d'en créer une."
                        .into()
                } else {
                    String::new()
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open(&mut self, cx: &mut Context<Self>) {
        let Some(till) = self.tills.get(self.till_idx) else {
            return;
        };
        let api = self.client.clone();
        if self
            .amount_input
            .read(cx)
            .text
            .trim()
            .parse::<f64>()
            .is_err()
        {
            self.status =
                "⚠ Écrivez le fond de caisse (mettez 0 s'il n'y a pas d'argent au départ).".into();
            cx.notify();
            return;
        }
        let body = json!({
            "till_id": till.id,
            "opening_float": self.amount_input.read(cx).text.parse::<f64>().unwrap_or_default(),
        });
        self.status = "Ouverture en cours…".into();
        cx.notify();
        cx.spawn(async move |this: WeakEntity<TillView>, cx: &mut AsyncApp| {
            let r = api.post("/till-sessions", body).await;
            this.update(cx, |this, cx| {
                this.status = match r {
                    Ok(_) => {
                        this.amount_input.update(cx, |i, cx| i.set_text("", cx));
                        "✓ Caisse ouverte. Bonne journée !".into()
                    }
                    Err(e) => crate::ui::friendly_error(&e),
                };
                this.refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        let Some((id, _)) = &self.session else { return };
        if self
            .amount_input
            .read(cx)
            .text
            .trim()
            .parse::<f64>()
            .is_err()
        {
            self.status = "⚠ Écrivez l'argent compté dans le tiroir avant de fermer.".into();
            cx.notify();
            return;
        }
        let api = self.client.clone();
        let body = json!({
            "counted": self.amount_input.read(cx).text.parse::<f64>().unwrap_or_default(),
        });
        let id = id.clone();
        self.status = "Fermeture en cours…".into();
        cx.notify();
        cx.spawn(async move |this: WeakEntity<TillView>, cx: &mut AsyncApp| {
            let r = api.post(&format!("/till-sessions/{id}/close"), body).await;
            this.update(cx, |this, cx| {
                match r {
                    Ok(v) => {
                        this.gap_report = format!(
                            "Attendu : {} FCFA  ·  Compté : {} FCFA  ·  Écart : {} FCFA",
                            money(v["expected"].as_str().unwrap_or("0")),
                            money(v["counted"].as_str().unwrap_or("0")),
                            money(v["gap"].as_str().unwrap_or("0")),
                        );
                        this.status = "✓ Caisse fermée.".into();
                        this.session = None;
                        this.amount_input.update(cx, |i, cx| i.set_text("", cx));
                    }
                    Err(e) => this.status = crate::ui::friendly_error(&e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for TillView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.session.is_some();

        let mut tills = div().flex().flex_wrap().gap_2();
        for (i, t) in self.tills.iter().enumerate() {
            let sel = i == self.till_idx;
            tills = tills.child(
                button(
                    ("till", i),
                    if sel {
                        format!("● {}", t.label)
                    } else {
                        format!("○ {}", t.label)
                    },
                    if sel { Kind::Primary } else { Kind::Secondary },
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _e, _w, cx| {
                        this.till_idx = i;
                        cx.notify();
                    }),
                ),
            );
        }

        let mut panel = card().child(
            div()
                .text_xl()
                .text_color(rgb(if open { c::ok() } else { c::muted() }))
                .child(match &self.session {
                    Some((_, opened)) => format!(
                        "La caisse est ouverte depuis le {}",
                        cell_text("opened_at", &serde_json::Value::String(opened.clone()))
                    ),
                    None => "La caisse est fermée".to_string(),
                }),
        );

        if !open {
            panel = panel
                .child(field("Quelle caisse ?", None, tills))
                .child(field(
                    "Fond de caisse (FCFA)",
                    Some("L'argent que vous mettez dans le tiroir pour commencer la journée (par exemple 10000)."),
                    div().w(px(260.)).child(self.amount_input.clone()),
                ))
                .child(
                    button("till-open", "Ouvrir la caisse", Kind::Primary)
                        .w(px(220.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| this.open(cx)),
                        ),
                );
        } else {
            panel = panel
                .child(field(
                    "Argent compté dans le tiroir (FCFA)",
                    Some("En fin de journée, comptez tout l'argent du tiroir et écrivez le total ici. Le logiciel calcule l'écart."),
                    div().w(px(260.)).child(self.amount_input.clone()),
                ))
                .child(
                    button("till-close", "Fermer la caisse", Kind::Danger)
                        .w(px(220.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| this.close(cx)),
                        ),
                );
        }
        if !self.gap_report.is_empty() {
            panel = panel.child(
                div()
                    .text_lg()
                    .text_color(rgb(c::ok()))
                    .child(self.gap_report.clone()),
            );
        }

        div()
            .id("till-scroll")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4()
            .child(title(
                "Caisse",
                Some("Ouvrir la caisse le matin, la fermer le soir"),
            ))
            .child(panel)
            .child(status_line(&self.status))
    }
}
