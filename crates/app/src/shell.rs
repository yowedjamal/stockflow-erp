use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, WeakEntity, Window,
};
use serde_json::{Map, Value};

use crate::api::{self, Client, ModuleInfo};
use crate::doc_browser::DocBrowser;
use crate::fiscal_view::FiscalView;
use crate::forms::{Cancelled, CreateForm, FormKind, Saved};
use crate::import_view::ImportView;
use crate::input::{Changed, TextInput};
use crate::invoice::{EditorDone, EditorKind, InvoiceEditor};
use crate::till_view::TillView;
use crate::ui::{
    button, c, cell_text, column_hidden, column_label, column_rank, column_width, friendly_error,
    status_line, title, Kind,
};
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

pub struct LoggedOut;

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
    search: Entity<TextInput>,
    _subs: Vec<Subscription>,
}

impl ShellView {
    pub fn new(session: Session, cx: &mut Context<Self>) -> Self {
        let client = Client::new(session.token.clone());
        let search = cx.new(|cx| TextInput::new("Rechercher dans la liste…", cx));
        let sub = cx.subscribe(&search, |_this, _e, _c: &Changed, cx| cx.notify());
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
            search,
            _subs: vec![sub],
        };
        cx.spawn(
            async move |this: WeakEntity<ShellView>, cx: &mut AsyncApp| {
                let mods = api::fetch_modules().await.unwrap_or_default();
                this.update(cx, |this, cx| {
                    // Filter the manifest by the session's grants — a cashier never
                    // sees the Admin entry (was: DROITS table driving menu build).
                    this.modules = mods.into_iter().filter(|m| this.allowed(&m.id)).collect();
                    this.status = String::new();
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
            self.status = "Cet espace sera bientôt disponible.".into();
            cx.notify();
            return;
        };
        let client = self.client.clone();
        self.status = "Chargement…".into();
        self.search.update(cx, |i, cx| i.set_text("", cx));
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
                            this.status = String::new();
                            this.rows = rows;
                        }
                        Err(e) => {
                            this.status = friendly_error(&e);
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
        let sub = cx.subscribe(&form, |this, _e, _s: &Cancelled, cx| {
            this.form = None;
            cx.notify();
        });
        self._subs.push(sub);
        self.form = Some(form);
        cx.notify();
    }

    fn render_grid(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut cols: Vec<&String> = self.headers.iter().filter(|h| !column_hidden(h)).collect();
        cols.sort_by_key(|h| column_rank(h));
        let q = self.search.read(cx).text.to_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();
        let shown: Vec<&Map<String, Value>> = self
            .rows
            .iter()
            .filter(|r| {
                words.is_empty() || {
                    let hay = cols
                        .iter()
                        .map(|k| cell_text(k, r.get(*k).unwrap_or(&Value::Null)))
                        .collect::<Vec<_>>()
                        .join(" ")
                        .to_lowercase();
                    words.iter().all(|w| hay.contains(w))
                }
            })
            .collect();

        if shown.is_empty() {
            let msg = if !self.status.is_empty() {
                self.status.clone()
            } else if self.rows.is_empty() {
                "Rien à afficher pour le moment. Utilisez le bouton bleu ci-dessus pour ajouter le premier élément.".into()
            } else {
                "Aucun résultat pour cette recherche.".into()
            };
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(status_line(&msg));
        }

        let mut head = div().flex().bg(rgb(c::HEAD)).px_3().py_2();
        for h in &cols {
            head = head.child(
                div()
                    .w(px(column_width(h)))
                    .text_sm()
                    .text_color(rgb(c::MUTED))
                    .child(column_label(h)),
            );
        }
        let mut body = div()
            .flex()
            .flex_col()
            .id("grid-body")
            .overflow_y_scroll()
            .flex_1();
        for (i, row) in shown.iter().enumerate() {
            let mut line =
                div()
                    .flex()
                    .px_3()
                    .py_2()
                    .bg(rgb(if i % 2 == 0 { c::ROW_A } else { c::ROW_B }));
            for h in &cols {
                line = line.child(
                    div()
                        .w(px(column_width(h)))
                        .overflow_hidden()
                        .child(cell_text(h, row.get(*h).unwrap_or(&Value::Null))),
                );
            }
            body = body.child(line);
        }
        div()
            .flex_1()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(rgb(c::BORDER))
            .child(head)
            .child(body)
            .child(
                div()
                    .px_3()
                    .py_1()
                    .text_sm()
                    .text_color(rgb(c::MUTED))
                    .child(format!("{} élément(s)", shown.len())),
            )
    }
}

impl gpui::EventEmitter<LoggedOut> for ShellView {}

fn subtitle(module_id: &str) -> Option<&'static str> {
    Some(match module_id {
        "catalog" => "Vos produits et services",
        "tiers" => "Vos clients et fournisseurs",
        "sales" => "Devis, commandes, livraisons et factures",
        "pos" => "Ouvrir et fermer la caisse",
        "payments" => "Échéances et règlements à suivre",
        "stock" => "Quantités disponibles en stock",
        "reports" => "Journal des ventes",
        "fiscal" => "Certification des factures auprès de la DGI",
        "admin" => "Importer vos données depuis une autre application",
        _ => return None,
    })
}

impl Render for ShellView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut sidebar = div()
            .w(px(240.))
            .h_full()
            .bg(rgb(0x14202b))
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_xl().pb_2().child("best-erp"));

        for (i, m) in self.modules.iter().enumerate() {
            let selected = i == self.selected;
            sidebar = sidebar.child(
                div()
                    .id(SharedString::from(m.id.clone()))
                    .px_3()
                    .py_2()
                    .min_h(px(40.))
                    .flex()
                    .items_center()
                    .rounded_md()
                    .bg(rgb(if selected { c::ACCENT } else { 0x14202b }))
                    .hover(|s| s.bg(rgb(c::ACCENT_DIM)))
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
        sidebar = sidebar
            .child(div().flex_1())
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(c::MUTED))
                    .child(format!("Connecté : {}", self.session.user.display_name)),
            )
            .child(
                button("logout", "Se déconnecter", Kind::Secondary).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_this, _e, _w, cx| cx.emit(LoggedOut)),
                ),
            );

        let module_label = self
            .modules
            .get(self.selected)
            .map(|m| m.label.clone())
            .unwrap_or_else(|| "best-erp".into());
        let module_id = self
            .modules
            .get(self.selected)
            .map(|m| m.id.clone())
            .unwrap_or_default();
        let module_id = module_id.as_str();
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

        let page = || {
            div()
                .flex_1()
                .min_h(px(0.))
                .p_6()
                .flex()
                .flex_col()
                .gap_4()
                .overflow_hidden()
        };
        let scroll = |id: &'static str| {
            div()
                .id(id)
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
        };
        let content = if let Some(editor) = &self.editor {
            page().child(scroll("editor-scroll").child(editor.clone()))
        } else if let Some(form) = &self.form {
            page().child(scroll("form-scroll").child(form.clone()))
        } else if let Some(f) = &self.fiscal {
            page().child(f.clone())
        } else if let Some(t) = &self.till {
            page().child(t.clone())
        } else if let Some(im) = &self.import {
            page().child(im.clone())
        } else if let Some(d) = &self.docs {
            page()
                .child(title(&module_label, subtitle(module_id)))
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .child(
                            button("new-invoice", "+ Nouvelle facture", Kind::Primary)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.open_editor(EditorKind::Invoice, cx);
                                    }),
                                ),
                        )
                        .child(
                            button("new-quote", "+ Nouveau devis", Kind::Secondary).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| {
                                    this.open_editor(EditorKind::Quote, cx);
                                }),
                            ),
                        ),
                )
                .child(d.clone())
        } else {
            let pane = page().child(title(&module_label, subtitle(module_id)));
            let form_kind = match module_id {
                "tiers" => Some(FormKind::Client),
                "catalog" => Some(FormKind::Product),
                _ => None,
            };
            let mut bar = div().flex().gap_3().items_center();
            if let Some(fk) = form_kind {
                bar = bar.child(
                    button(
                        "new-entity",
                        if fk == FormKind::Client {
                            "+ Nouveau client"
                        } else {
                            "+ Nouveau produit"
                        },
                        Kind::Primary,
                    )
                    .flex_shrink_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            this.open_form(fk, cx);
                        }),
                    ),
                );
            }
            if list_endpoint(module_id).is_some() {
                bar = bar
                    .child(div().w(px(320.)).child(self.search.clone()))
                    .child(
                        button("refresh", "Actualiser", Kind::Secondary).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| this.load(cx)),
                        ),
                    );
            }
            pane.child(bar).child(self.render_grid(cx))
        };

        div()
            .size_full()
            .flex()
            .bg(rgb(c::BG))
            .text_color(rgb(c::TEXT))
            .child(sidebar)
            .child(content)
    }
}
