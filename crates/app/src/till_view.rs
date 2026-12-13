//! Caisse — till session open/close with gap report (was OP_CAISSE + ETAT_ClotCA).

use gpui::{
    div, px, rgb, white, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, Styled, WeakEntity, Window,
};
use serde_json::json;

use crate::api::Client;
use crate::input::TextInput;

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
            amount_input: cx.new(|cx| TextInput::new("Montant", cx).numeric(true)),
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
                    "Aucune caisse configurée — créez-en une dans les données de base".into()
                } else {
                    format!("{} caisse(s)", this.tills.len())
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
        let body = json!({
            "till_id": till.id,
            "opening_float": self.amount_input.read(cx).text.parse::<f64>().unwrap_or_default(),
        });
        self.status = "Ouverture…".into();
        cx.notify();
        cx.spawn(async move |this: WeakEntity<TillView>, cx: &mut AsyncApp| {
            let r = api.post("/till-sessions", body).await;
            this.update(cx, |this, cx| {
                this.status = match r {
                    Ok(_) => "Session ouverte".into(),
                    Err(e) => format!("Erreur : {e}"),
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
        let api = self.client.clone();
        let body = json!({
            "counted": self.amount_input.read(cx).text.parse::<f64>().unwrap_or_default(),
        });
        let id = id.clone();
        self.status = "Clôture…".into();
        cx.notify();
        cx.spawn(async move |this: WeakEntity<TillView>, cx: &mut AsyncApp| {
            let r = api.post(&format!("/till-sessions/{id}/close"), body).await;
            this.update(cx, |this, cx| {
                match r {
                    Ok(v) => {
                        this.gap_report = format!(
                            "Attendu : {} · Compté : {} · Écart : {}",
                            v["expected"].as_str().unwrap_or("?"),
                            v["counted"].as_str().unwrap_or("?"),
                            v["gap"].as_str().unwrap_or("?"),
                        );
                        this.status = "Session clôturée".into();
                        this.session = None;
                    }
                    Err(e) => this.status = format!("Erreur : {e}"),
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
        let session_label = match &self.session {
            Some((_, opened)) => format!("Session ouverte depuis {opened}"),
            None => "Aucune session ouverte".to_string(),
        };
        let till_label = self
            .tills
            .get(self.till_idx)
            .map(|t| t.label.clone())
            .unwrap_or_else(|| "—".into());

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().text_xl().child("Caisse"))
            .child(
                div()
                    .p_4()
                    .rounded_md()
                    .bg(rgb(0x141a22))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().child(session_label))
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .items_center()
                            .child(div().text_sm().text_color(rgb(0x8b949e)).child("Caisse :"))
                            .child(
                                div()
                                    .id("till-cycle")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(0x30363d))
                                    .cursor_pointer()
                                    .child(format!("{} ▶", till_label))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _e, _w, cx| {
                                            if !this.tills.is_empty() {
                                                this.till_idx =
                                                    (this.till_idx + 1) % this.tills.len();
                                                cx.notify();
                                            }
                                        }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .items_center()
                            .child(div().w(px(200.)).child(self.amount_input.clone()))
                            .child(
                                div()
                                    .id("till-open")
                                    .px_3()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(rgb(0x2f81f7))
                                    .text_color(white())
                                    .cursor_pointer()
                                    .child("Ouvrir (fond de caisse)")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _e, _w, cx| {
                                            this.open(cx);
                                        }),
                                    ),
                            )
                            .child(
                                div()
                                    .id("till-close")
                                    .px_3()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(rgb(0x5c1f1f))
                                    .text_color(white())
                                    .cursor_pointer()
                                    .child("Clôturer (compté)")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _e, _w, cx| {
                                            this.close(cx);
                                        }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x6fd08c))
                            .child(self.gap_report.clone()),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x8b949e))
                    .child(self.status.clone()),
            )
    }
}
