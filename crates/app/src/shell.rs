use gpui::{
    div, px, rgb, white, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, WeakEntity, Window,
};
use serde_json::{Map, Value};

use crate::api::{self, Client, ModuleInfo};
use crate::doc_browser::DocBrowser;
use crate::fiscal_view::FiscalView;
use crate::forms::{CreateForm, FormKind, Saved};
use crate::import_view::ImportView;
use crate::invoice::{EditorDone, EditorKind, InvoiceEditor};
use crate::till_view::TillView;
use best_domain::{Module, ModuleGrant, Session};

/// List endpoint per module — first slice of each module's list view.
fn list_endpoint(module_id: &str) -> Option<&'static str> {
    Some(match module_id {
        "catalog" => "/products",
        "tiers" => "/clients",
        "sales" => "/invoices",
        "pos" => "/tills",
        "payments" => "/installments/due",
        "stock" => "/stock/levels",
        "reports" => "/reports/sales-journal",
        _ => return None,
    })
}

fn extract_rows(v: &Value) -> Vec<Map<String, Value>> {
    let arr = match v {
        Value::Array(a) => a.clone(),
        Value::Object(o) => o
            .values()
            .find_map(|v| v.as_array().cloned())
            .unwrap_or_default(),
        _ => return Vec::new(),
    };
    arr.into_iter()
        .filter_map(|v| v.as_object().cloned())
        .collect()
}

pub struct ShellView {
    session: Session,
    client: Client,
    modules: Vec<ModuleInfo>,
    selected: usize,
    headers: Vec<String>,
    rows: Vec<Map<String, Value>>,
    status: String,
    editor: Option<Entity<InvoiceEditor>>,
    fiscal: Option<Entity<FiscalView>>,
    import: Option<Entity<ImportView>>,
    till: Option<Entity<TillView>>,
    docs: Option<Entity<DocBrowser>>,
    form: Option<Entity<CreateForm>>,
    _subs: Vec<Subscription>,
}

impl ShellView {
    pub fn new(session: Session, cx: &mut Context<Self>) -> Self {
        let client = Client::new(session.token.clone());
        let view = ShellView {
            session,
            client,
            modules: Vec::new(),
            selected: 0,
            headers: Vec::new(),
            rows: Vec::new(),
            status: "Chargement…".into(),
            editor: None,
            fiscal: None,
            import: None,
            till: None,
            docs: None,
            form: None,
            _subs: Vec::new(),
        };
        cx.spawn(
            async move |this: WeakEntity<ShellView>, cx: &mut AsyncApp| {
                let mods = api::fetch_modules().await.unwrap_or_default();
                this.update(cx, |this, cx| {
                    // Filter the manifest by the session's grants — a cashier never
                    // sees the Admin entry (was: DROITS table driving menu build).
                    this.modules = mods.into_iter().filter(|m| this.allowed(&m.id)).collect();
                    this.status = format!("Connecté : {}", this.session.user.display_name);
                    this.load(cx);
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
        view
    }

    fn allowed(&self, module_id: &str) -> bool {
        if self.session.user.is_supervisor {
            return true;
        }
        let module: Option<Module> = serde_json::from_str(&format!("\"{module_id}\"")).ok();
        module.is_some_and(|m| {
            self.session
                .grants
                .iter()
                .any(|g: &ModuleGrant| g.module == m)
        })
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.modules.get(self.selected) else {
            return;
        };
        let Some(path) = list_endpoint(&m.id) else {
            self.headers.clear();
            self.rows.clear();
            self.status = "Module à venir".into();
            cx.notify();
            return;
        };
        let client = self.client.clone();
        self.status = "Chargement…".into();
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<ShellView>, cx: &mut AsyncApp| {
                let result = client.get(path).await;
                this.update(cx, |this, cx| {
                    match result {
                        Ok(v) => {
                            let rows = extract_rows(&v);
                            this.headers = rows
                                .first()
                                .map(|r| r.keys().cloned().collect())
                                .unwrap_or_default();
                            this.status = format!("{} lignes", rows.len());
                            this.rows = rows;
                        }
                        Err(e) => {
                            this.status = format!("Erreur : {e}");
                            this.rows.clear();
                            this.headers.clear();
                        }
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn open_editor(&mut self, kind: EditorKind, cx: &mut Context<Self>) {
        let editor = cx.new(|cx| InvoiceEditor::of_kind(kind, self.client.clone(), cx));
        let sub = cx.subscribe(&editor, |this, _e, ev: &EditorDone, cx| {
            this.editor = None;
            if ev.saved {
                this.docs = None; // refresh the document browser on next render
            }
            cx.notify();
        });
        self._subs.push(sub);
        self.editor = Some(editor);
        cx.notify();
    }

    fn open_form(&mut self, kind: FormKind, cx: &mut Context<Self>) {
        let form = cx.new(|cx| CreateForm::new(kind, self.client.clone(), cx));
        let sub = cx.subscribe(&form, |this, _e, _s: &Saved, cx| {
            this.form = None;
            this.load(cx);
            cx.notify();
        });
        self._subs.push(sub);
        self.form = Some(form);
        cx.notify();
    }

    fn render_grid(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        let mut table = div().flex().flex_col().gap_0().flex_1().overflow_hidden();
        // header
        let mut head = div().flex().bg(rgb(0x1c2128)).p_2();
        for h in &self.headers {
            head = head.child(
                div()
                    .w(px(160.))
                    .text_xs()
                    .text_color(rgb(0x8b949e))
                    .child(h.clone()),
            );
        }
        table = table.child(head);
        let mut body = div().flex().flex_col().id("grid-body").overflow_y_scroll();
        for (i, row) in self.rows.iter().enumerate() {
            let mut line = div().flex().p_2().bg(if i % 2 == 0 {
                rgb(0x141a22)
            } else {
                rgb(0x10151c)
            });
            for h in &self.headers {
                let cell = row
                    .get(h)
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                line = line.child(div().w(px(160.)).text_sm().child(cell));
            }
            body = body.child(line);
        }
        table.child(body)
    }
}

impl Render for ShellView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut sidebar = div()
            .w(px(220.))
            .h_full()
            .bg(rgb(0x14202b))
            .text_color(white())
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_lg().child("best-erp"));

        for (i, m) in self.modules.iter().enumerate() {
            let bg = if i == self.selected {
                rgb(0x2f81f7)
            } else {
                rgb(0x14202b)
            };
            sidebar = sidebar.child(
                div()
                    .id(SharedString::from(m.id.clone()))
                    .p_2()
                    .rounded_md()
                    .bg(bg)
                    .cursor_pointer()
                    .child(m.label.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            this.selected = i;
                            this.editor = None;
                            this.fiscal = None;
                            this.import = None;
                            this.till = None;
                            this.docs = None;
                            this.form = None;
                            this.load(cx);
                            cx.notify();
                        }),
                    ),
            );
        }

        let module_label = self
            .modules
            .get(self.selected)
            .map(|m| m.label.clone())
            .unwrap_or_else(|| "best-erp".into());

        // Dedicated screens for the modules that have one; generic grid else.
        let module_id = self
            .modules
            .get(self.selected)
            .map(|m| m.id.as_str())
            .unwrap_or("");
        if self.fiscal.is_none() && module_id == "fiscal" {
            self.fiscal = Some(cx.new(|cx| FiscalView::new(self.client.clone(), cx)));
        }
        if self.import.is_none() && module_id == "admin" {
            self.import = Some(cx.new(|cx| ImportView::new(self.client.clone(), cx)));
        }
        if self.till.is_none() && module_id == "pos" {
            self.till = Some(cx.new(|cx| TillView::new(self.client.clone(), cx)));
        }
        if self.docs.is_none() && module_id == "sales" {
            self.docs = Some(cx.new(|cx| DocBrowser::new(self.client.clone(), cx)));
        }

        let content = if let Some(editor) = &self.editor {
            div().flex_1().p_6().child(editor.clone())
        } else if let Some(form) = &self.form {
            div().flex_1().p_6().child(form.clone())
        } else if let Some(f) = &self.fiscal {
            div().flex_1().p_6().overflow_hidden().child(f.clone())
        } else if let Some(t) = &self.till {
            div().flex_1().p_6().overflow_hidden().child(t.clone())
        } else if let Some(im) = &self.import {
            div().flex_1().p_6().overflow_hidden().child(im.clone())
        } else if let Some(d) = &self.docs {
            // Sales: doc browser + creation actions.
            div()
                .flex_1()
                .p_6()
                .flex()
                .flex_col()
                .gap_4()
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .child(
                            div()
                                .id("new-invoice")
                                .px_3()
                                .py_1p5()
                                .rounded_md()
                                .bg(rgb(0x2f81f7))
                                .text_color(white())
                                .cursor_pointer()
                                .child("Nouvelle facture")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.open_editor(EditorKind::Invoice, cx);
                                    }),
                                ),
                        )
                        .child(
                            div()
                                .id("new-quote")
                                .px_3()
                                .py_1p5()
                                .rounded_md()
                                .bg(rgb(0x30363d))
                                .cursor_pointer()
                                .child("Nouveau devis")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.open_editor(EditorKind::Quote, cx);
                                    }),
                                ),
                        ),
                )
                .child(d.clone())
        } else {
            let mut pane = div().flex_1().p_6().flex().flex_col().gap_4();
            pane = pane.child(div().text_xl().child(module_label));
            // Create buttons on reference-data modules.
            let form_kind = match module_id {
                "tiers" => Some(FormKind::Client),
                "catalog" => Some(FormKind::Product),
                _ => None,
            };
            if let Some(fk) = form_kind {
                pane = pane.child(
                    div()
                        .id("new-entity")
                        .px_3()
                        .py_1p5()
                        .rounded_md()
                        .bg(rgb(0x2f81f7))
                        .text_color(white())
                        .cursor_pointer()
                        .w(px(170.))
                        .child(if fk == FormKind::Client {
                            "+ Client"
                        } else {
                            "+ Produit"
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _e, _w, cx| {
                                this.open_form(fk, cx);
                            }),
                        ),
                );
            }
            pane.child(self.render_grid(cx)).child(
                div()
                    .text_sm()
                    .text_color(rgb(0x8b949e))
                    .child(self.status.clone()),
            )
        };

        div()
            .size_full()
            .flex()
            .bg(rgb(0x0f141a))
            .text_color(rgb(0xe6e6e6))
            .child(sidebar)
            .child(content)
    }
}
