//! Journal d'audit — read-only trail of who did what, when.
//! Replaces nothing (new screen); reads GET /audit served by routes/audit_log.rs.

use crate::api::Client;
use crate::grid::JsonTable;
use crate::ui::{button, c, friendly_error, status_line, Kind};
use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, IntoElement, ParentElement, Render,
    Styled, WeakEntity, Window,
};
use gpui_component::table::{Table, TableState};
use serde_json::{Map, Value};

const COLS: [&str; 5] = ["at", "display_name", "action", "entity_type", "detail"];

pub struct AuditView {
    client: Client,
    rows: Vec<Map<String, Value>>,
    table: Option<Entity<TableState<JsonTable>>>,
    grid_dirty: bool,
    status: String,
    busy: bool,
}

impl AuditView {
    pub fn new(client: Client, cx: &mut Context<Self>) -> Self {
        let mut v = AuditView {
            client,
            rows: Vec::new(),
            table: None,
            grid_dirty: false,
            status: String::new(),
            busy: false,
        };
        v.load(cx);
        v
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let api = self.client.clone();
        cx.spawn(
            async move |this: WeakEntity<AuditView>, cx: &mut AsyncApp| {
                let r = api.get("/audit").await;
                this.update(cx, |this, cx| {
                    this.busy = false;
                    match r {
                        Ok(v) => {
                            this.rows = v
                                .as_array()
                                .cloned()
                                .unwrap_or_default()
                                .into_iter()
                                .filter_map(|o| o.as_object().cloned())
                                .collect();
                            this.grid_dirty = true;
                            this.status = String::new();
                        }
                        Err(e) => this.status = friendly_error(&e),
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn grid(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let ks: Vec<String> = COLS.iter().map(|s| s.to_string()).collect();
        if self.table.is_none() {
            let t =
                cx.new(|cx| TableState::new(JsonTable::new(ks.clone(), String::new()), window, cx));
            self.table = Some(t);
            self.grid_dirty = true;
        }
        let st = self.table.clone().unwrap();
        if self.grid_dirty || st.read(cx).delegate().cols != ks {
            let rows = self.rows.clone();
            st.update(cx, |t, cx| {
                let d = t.delegate_mut();
                d.set_cols(ks);
                d.rows = rows;
                d.empty_msg =
                    "Aucun événement journalisé pour le moment. Les connexions, créations, modifications et certifications y apparaîtront."
                        .into();
                t.refresh(cx);
            });
            self.grid_dirty = false;
        }
        div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(rgb(c::border()))
            .child(Table::new(&st).stripe(true))
            .child(
                div()
                    .px_3()
                    .py_1()
                    .text_sm()
                    .text_color(rgb(c::muted()))
                    .child(format!(
                        "{} événement(s) — les 300 derniers",
                        self.rows.len()
                    )),
            )
    }
}

impl Render for AuditView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .size_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Journal d'audit"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(c::muted()))
                                    .child("Qui a fait quoi, quand — connexions, créations, modifications, suppressions, certifications."),
                            ),
                    )
                    .child(
                        button("audit-refresh", "Rafraîchir", Kind::Secondary).on_click(
                            cx.listener(|this, _e, _w, cx| {
                                this.load(cx);
                            }),
                        ),
                    ),
            )
            .child(self.grid(window, cx))
            .child(status_line(&self.status))
    }
}
