use gpui::{
    div, prelude::FluentBuilder, px, rgb, App, AppContext, AsyncApp, Context, Entity,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window,
};
use gpui_component::table::{Table, TableEvent, TableState};
use gpui_component::WindowExt;
use serde_json::{Map, Value};

use crate::api::{self, Client, ModuleInfo};
use crate::audit_view::AuditView;
use crate::dashboard_view::{DashboardView, Go, Shortcut};
use crate::doc_browser::DocBrowser;
use crate::finance_view::FinanceView;
use crate::fiscal_view::FiscalView;
use crate::forms::{Cancelled, CreateForm, FormKind, Saved};
use crate::grid::JsonTable;
use crate::import_view::ImportView;
use crate::input::{Changed, TextInput};
use crate::invoice::{EditorDone, EditorKind, InvoiceEditor};
use crate::purchases_view::PurchasesView;
use crate::till_view::TillView;
use crate::ui::{
    button, c, cell_text, column_hidden, column_label, column_rank, friendly_error, header,
    status_line, title, Kind,
};
use crate::roles_view::RolesView;
use crate::users_view::UsersView;
use best_domain::{Module, ModuleGrant, Session};

/// List endpoint per module — first slice of each module's list view.
fn list_endpoint(module_id: &str) -> Option<&'static str> {
    Some(match module_id {
        "catalog" => "/products",
        "tiers" => "/clients",
        "sales" => "/invoices",
        "pos" => "/tills",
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
    dashboard: Option<Entity<DashboardView>>,
    purchases: Option<Entity<PurchasesView>>,
    finance: Option<Entity<FinanceView>>,
    users: Option<Entity<UsersView>>,
    audit: Option<Entity<AuditView>>,
    roles: Option<Entity<RolesView>>,
    admin_tab: usize, // 0 = utilisateurs, 1 = import, 2 = audit, 3 = rôles
    form: Option<Entity<CreateForm>>,
    search: Entity<TextInput>,
    table: Option<Entity<TableState<JsonTable>>>,
    tiers_tab: usize,
    sel_ix: Option<usize>,
    grid_dirty: bool,
    last_query: String,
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
            dashboard: None,
            purchases: None,
            finance: None,
            users: None,
            audit: None,
            roles: None,
            admin_tab: 0,
            form: None,
            search,
            table: None,
            tiers_tab: 0,
            sel_ix: None,
            grid_dirty: true,
            last_query: String::new(),
            _subs: vec![sub],
        };
        cx.spawn(
            async move |this: WeakEntity<ShellView>, cx: &mut AsyncApp| {
                let mods = api::fetch_modules().await.unwrap_or_default();
                this.update(cx, |this, cx| {
                    // Filter the manifest by the session's grants — a cashier never
                    // sees the Admin entry (was: DROITS table driving menu build).
                    this.modules = mods.into_iter().filter(|m| this.allowed(&m.id)).collect();
                    this.modules.insert(
                        0,
                        ModuleInfo {
                            id: "home".into(),
                            label: "Accueil".into(),
                        },
                    );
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

    /// List endpoint for the current module — Tiers toggles clients/suppliers.
    fn list_path(&self, module_id: &str) -> Option<&'static str> {
        if module_id == "tiers" {
            return Some(if self.tiers_tab == 1 {
                "/suppliers"
            } else {
                "/clients"
            });
        }
        list_endpoint(module_id)
    }

    /// Form kind + REST base for modules whose rows can be edited/disabled.
    fn entity_meta(&self, module_id: &str) -> Option<(FormKind, &'static str)> {
        match module_id {
            "tiers" if self.tiers_tab == 1 => Some((FormKind::Supplier, "/suppliers")),
            "tiers" => Some((FormKind::Client, "/clients")),
            "catalog" => Some((FormKind::Product, "/products")),
            _ => None,
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.sel_ix = None;
        let Some(m) = self.modules.get(self.selected) else {
            return;
        };
        if m.id == "home" {
            self.status = String::new();
            cx.notify();
            return;
        }
        let Some(path) = self.list_path(&m.id) else {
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
                            this.grid_dirty = true;
                        }
                        Err(e) => {
                            this.status = friendly_error(&e);
                            this.rows.clear();
                            this.headers.clear();
                            this.grid_dirty = true;
                        }
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn select(&mut self, i: usize, cx: &mut Context<Self>) {
        self.selected = i;
        self.editor = None;
        self.fiscal = None;
        self.import = None;
        self.till = None;
        self.docs = None;
        self.dashboard = None;
        self.purchases = None;
        self.finance = None;
        self.users = None;
        self.audit = None;
        self.roles = None;
        self.form = None;
        self.load(cx);
        cx.notify();
    }

    fn open_editor(&mut self, kind: EditorKind, cx: &mut Context<Self>) {
        let editor = cx.new(|cx| InvoiceEditor::of_kind(kind, self.client.clone(), cx));
        let sub = cx.subscribe(&editor, |this, _e, ev: &EditorDone, cx| {
            this.editor = None;
            if ev.saved {
                this.docs = None; // refresh the document browser on next render
                this.dashboard = None;
                this.purchases = None;
            }
            cx.notify();
        });
        self._subs.push(sub);
        self.editor = Some(editor);
        cx.notify();
    }

    fn open_form(&mut self, kind: FormKind, cx: &mut Context<Self>) {
        let form = cx.new(|cx| CreateForm::new(kind, self.client.clone(), cx));
        self.show_form(form, cx);
    }

    fn open_form_edit(&mut self, kind: FormKind, row: Map<String, Value>, cx: &mut Context<Self>) {
        let form = cx.new(|cx| CreateForm::edit(kind, self.client.clone(), &row, cx));
        self.show_form(form, cx);
    }

    fn show_form(&mut self, form: Entity<CreateForm>, cx: &mut Context<Self>) {
        let sub = cx.subscribe(&form, |this, _e, _s: &Saved, cx| {
            this.form = None;
            this.dashboard = None;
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

    fn selected_row(&self, cx: &App) -> Option<Map<String, Value>> {
        self.sel_ix.and_then(|i| {
            self.table
                .as_ref()
                .and_then(|t| t.read(cx).delegate().rows.get(i).cloned())
        })
    }

    fn edit_selected(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.modules.get(self.selected) else {
            return;
        };
        let Some((fk, _)) = self.entity_meta(&m.id) else {
            return;
        };
        let Some(row) = self.selected_row(cx) else {
            return;
        };
        self.open_form_edit(fk, row, cx);
    }

    /// Build a printable HTML table of the current list and open it in the
    /// browser — window.print() pops the print dialog.
    fn print_grid(&mut self, cx: &mut Context<Self>) {
        let title = "Journal des ventes";
        let mut cols: Vec<&String> = self.headers.iter().filter(|h| !column_hidden(h)).collect();
        cols.sort_by_key(|h| column_rank(h));
        let mut body = String::new();
        for r in &self.rows {
            body.push_str("<tr>");
            for k in &cols {
                body.push_str(&format!(
                    "<td>{}</td>",
                    cell_text(k, r.get(*k).unwrap_or(&Value::Null))
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                ));
            }
            body.push_str("</tr>");
        }
        let head: String = cols
            .iter()
            .map(|k| format!("<th>{}</th>", column_label(k)))
            .collect();
        let today = chrono::Local::now().format("%d/%m/%Y %H:%M");
        let html = format!(
            r#"<!DOCTYPE html><html lang="fr"><head><meta charset="utf-8"><title>{title}</title>
<style>
@page {{ size: A4 landscape; margin: 14mm }}
body {{ font-family: "Segoe UI", Arial, sans-serif; font-size: 12px; color: #111 }}
table {{ width: 100%; border-collapse: collapse }}
th {{ background: #f1f5f9; text-align: left; padding: 6px 8px; border-bottom: 2px solid #cbd5e1 }}
td {{ padding: 5px 8px; border-bottom: 1px solid #e5e7eb }}
.foot {{ margin-top: 20px; font-size: 11px; color: #94a3b8 }}
</style>
<script>window.onload = function () {{ window.print(); }}</script>
</head><body><h2>{title}</h2><table><thead><tr>{head}</tr></thead><tbody>{body}</tbody></table>
<div class="foot">StockFlow — imprimé le {today}</div></body></html>"#
        );
        let file = std::env::temp_dir().join("stockflow-etat.html");
        match std::fs::write(&file, &html)
            .map_err(|e| e.to_string())
            .and_then(|_| {
                std::process::Command::new("cmd")
                    .args(["/c", "start", "", &file.to_string_lossy()])
                    .spawn()
                    .map_err(|e| e.to_string())
            }) {
            Ok(_) => self.status = "✓ État ouvert — la boîte d'impression s'affiche.".into(),
            Err(e) => self.status = format!("⚠ Impression impossible : {e}"),
        }
        cx.notify();
    }

    /// Confirm dialog → soft delete → reload the list.
    fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.modules.get(self.selected) else {
            return;
        };
        let Some((_fk, base)) = self.entity_meta(&m.id) else {
            return;
        };
        let Some(row) = self.selected_row(cx) else {
            return;
        };
        let Some(id) = row.get("id").and_then(|v| v.as_str()).map(String::from) else {
            return;
        };
        let name = ["name", "label", "reference", "number"]
            .iter()
            .find_map(|k| row.get(*k).and_then(|v| v.as_str()))
            .unwrap_or("cet élément")
            .to_string();
        let client = self.client.clone();
        let weak = cx.weak_entity();
        let path = format!("{base}/{id}");
        window.open_dialog(cx, move |dialog, _w, _cx| {
            use gpui_component::button::ButtonVariant;
            let client = client.clone();
            let path = path.clone();
            let weak = weak.clone();
            dialog
                .title("Désactiver cet élément ?")
                .child(format!(
                    "« {name} » sera retiré des listes et ne pourra plus être utilisé \
                     dans de nouvelles opérations. Son historique est conservé.",
                ))
                .confirm()
                .button_props(
                    gpui_component::dialog::DialogButtonProps::default()
                        .ok_text("Désactiver")
                        .ok_variant(ButtonVariant::Danger)
                        .cancel_text("Annuler"),
                )
                .on_ok(move |_ev, _w, cx| {
                    let client = client.clone();
                    let path = path.clone();
                    let weak = weak.clone();
                    cx.spawn(async move |cx: &mut AsyncApp| {
                        let r = client.del(&path).await;
                        weak.update(cx, |this, cx| {
                            match r {
                                Ok(_) => {
                                    this.status = "Élément désactivé.".into();
                                    this.load(cx);
                                }
                                Err(e) => this.status = friendly_error(&e),
                            }
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                    true
                })
        });
    }

    /// Tab bar for Tiers — switches between clients and suppliers.
    fn tiers_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = |id: &'static str, label: &'static str, active: bool| {
            button(
                id,
                label,
                if active {
                    Kind::Primary
                } else {
                    Kind::Secondary
                },
            )
        };
        div()
            .flex()
            .gap_2()
            .child(
                tab("tab-clients", "Clients", self.tiers_tab == 0).on_click(cx.listener(
                    |this, _e, _w, cx| {
                        this.tiers_tab = 0;
                        this.load(cx);
                        cx.notify();
                    },
                )),
            )
            .child(
                tab("tab-suppliers", "Fournisseurs", self.tiers_tab == 1).on_click(cx.listener(
                    |this, _e, _w, cx| {
                        this.tiers_tab = 1;
                        this.load(cx);
                        cx.notify();
                    },
                )),
            )
    }

    /// Bar shown when a row is selected — Modifier / Désactiver / clear.
    fn selection_bar(&self, module_id: &str, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        self.entity_meta(module_id)?;
        let row = self.selected_row(cx)?;
        let name = ["name", "label", "reference", "number"]
            .iter()
            .find_map(|k| row.get(*k).and_then(|v| v.as_str()))
            .unwrap_or("élément")
            .to_string();
        Some(
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                .py_2()
                .rounded_lg()
                .bg(rgb(c::accent_soft()))
                .child(
                    div()
                        .flex_1()
                        .text_sm()
                        .text_color(rgb(c::text()))
                        .child(format!("Sélectionné : {name}")),
                )
                .child(
                    button("row-edit", "Modifier", Kind::Primary)
                        .on_click(cx.listener(|this, _e, _w, cx| this.edit_selected(cx))),
                )
                .child(
                    button("row-del", "Désactiver", Kind::Danger)
                        .on_click(cx.listener(|this, _e, w, cx| this.delete_selected(w, cx))),
                )
                .child(
                    button("row-clear", "✕", Kind::Secondary).on_click(cx.listener(
                        |this, _e, _w, cx| {
                            this.sel_ix = None;
                            if let Some(t) = &this.table {
                                t.update(cx, |t, cx| t.clear_selection(cx));
                            }
                            cx.notify();
                        },
                    )),
                )
                .into_any_element(),
        )
    }

    fn render_grid(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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

        // Sync the table delegate only when data/query actually changed —
        // the widget keeps its own sort/resize state across renders.
        let keys: Vec<String> = cols.iter().map(|s| s.to_string()).collect();
        if self.table.is_none() {
            let t = cx.new(|cx| {
                TableState::new(
                    JsonTable::new(keys.clone(), "Rien à afficher.".into()),
                    window,
                    cx,
                )
            });
            let sub = cx.subscribe(&t, |this, _t, ev: &TableEvent, cx| match ev {
                TableEvent::SelectRow(ix) => {
                    this.sel_ix = Some(*ix);
                    cx.notify();
                }
                TableEvent::DoubleClickedRow(ix) => {
                    this.sel_ix = Some(*ix);
                    this.edit_selected(cx);
                }
                _ => {}
            });
            self._subs.push(sub);
            self.table = Some(t);
            self.grid_dirty = true;
        }
        let st = self.table.clone().unwrap();
        let need_sync =
            self.grid_dirty || self.last_query != q || st.read(cx).delegate().cols != keys;
        if need_sync {
            let rows: Vec<Map<String, Value>> = shown.iter().map(|r| (*r).clone()).collect();
            st.update(cx, |t, cx| {
                let d = t.delegate_mut();
                d.set_cols(keys);
                d.rows = rows;
                d.empty_msg = "Aucun élément.".into();
                t.refresh(cx);
                t.clear_selection(cx);
            });
            self.sel_ix = None;
            self.grid_dirty = false;
            self.last_query = q;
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
        "payments" => "Encaissements, échéances et dépenses",
        "stock" => "Quantités disponibles en stock",
        "purchasing" => "Commandes fournisseurs et réceptions",
        "finance" => "Encaissements, échéances et dépenses",
        "reports" => "Journal des ventes",
        "fiscal" => "Certification des factures auprès de la DGI",
        "admin" => "Utilisateurs et import de données",
        _ => return None,
    })
}

impl Render for ShellView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut sidebar = div()
            .w(px(250.))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(c::sidebar()))
            .text_color(gpui::white())
            .p_4()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .pb_4()
                    .child(crate::brand::mark(36.))
                    .child(div().text_xl().child(crate::brand::APP_NAME)),
            );

        let mut nav = div()
            .id("nav")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1();
        for (i, m) in self.modules.iter().enumerate() {
            let selected = i == self.selected;
            nav = nav.child(
                div()
                    .id(SharedString::from(m.id.clone()))
                    .px_3()
                    .py_2()
                    .min_h(px(42.))
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded_lg()
                    .bg(if selected {
                        rgb(c::accent())
                    } else {
                        rgb(c::sidebar())
                    })
                    .hover(|s| s.bg(rgb(c::sidebar_hover())))
                    .cursor_pointer()
                    .child(
                        crate::icons::module_icon(&m.id, 20.).text_color(if selected {
                            gpui::white()
                        } else {
                            gpui::rgba(0xffffffcc).into()
                        }),
                    )
                    .child(m.label.clone())
                    .on_click(cx.listener(move |this, _e, _w, cx| {
                        this.select(i, cx);
                    })),
            );
        }
        sidebar = sidebar
            .child(nav)
            .child(
                div()
                    .pt_2()
                    .px_2()
                    .text_sm()
                    .text_color(gpui::rgba(0xffffffb3))
                    .child(format!("Connecté : {}", self.session.user.display_name)),
            )
            .child(
                div()
                    .id("theme-toggle")
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(c::sidebar_hover())))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        crate::icons::named(if c::is_dark() { "sun" } else { "moon" }, 18.)
                            .text_color(gpui::rgba(0xffffffcc)),
                    )
                    .child(if c::is_dark() {
                        "Mode clair"
                    } else {
                        "Mode sombre"
                    })
                    .on_click(cx.listener(|_this, _e, _w, cx| {
                        c::toggle();
                        crate::ui::sync_lib_theme(cx);
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("logout")
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(c::sidebar_hover())))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(crate::icons::named("logout", 18.).text_color(gpui::rgba(0xffffffcc)))
                    .child("Se déconnecter")
                    .on_click(cx.listener(|_this, _e, _w, cx| cx.emit(LoggedOut))),
            );

        let module_label = self
            .modules
            .get(self.selected)
            .map(|m| m.label.clone())
            .unwrap_or_else(|| crate::brand::APP_NAME.into());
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
        if self.users.is_none() && module_id == "admin" {
            self.users = Some(cx.new(|cx| UsersView::new(self.client.clone(), cx)));
        }
        if self.audit.is_none() && module_id == "admin" {
            self.audit = Some(cx.new(|cx| AuditView::new(self.client.clone(), cx)));
        }
        if self.roles.is_none() && module_id == "admin" {
            self.roles = Some(cx.new(|cx| RolesView::new(self.client.clone(), cx)));
        }
        if self.till.is_none() && module_id == "pos" {
            self.till = Some(cx.new(|cx| TillView::new(self.client.clone(), cx)));
        }
        if self.docs.is_none() && module_id == "sales" {
            self.docs = Some(cx.new(|cx| DocBrowser::new(self.client.clone(), cx)));
        }
        if self.purchases.is_none() && module_id == "purchasing" {
            self.purchases = Some(cx.new(|cx| PurchasesView::new(self.client.clone(), cx)));
        }
        if self.finance.is_none() && (module_id == "finance" || module_id == "payments") {
            self.finance = Some(cx.new(|cx| FinanceView::new(self.client.clone(), cx)));
        }
        if self.dashboard.is_none() && module_id == "home" {
            let name = self.session.user.display_name.clone();
            let grants = self.session.grants.clone();
            let supervisor = self.session.user.is_supervisor;
            let dash = cx.new(|cx| {
                DashboardView::new(self.client.clone(), name, grants, supervisor, cx)
            });
            let sub = cx.subscribe(&dash, |this, _e, s: &Shortcut, cx| match s.0 {
                Go::NewInvoice => this.open_editor(EditorKind::Invoice, cx),
                Go::NewPO => this.open_editor(EditorKind::PurchaseOrder, cx),
                Go::NewClient => {
                    this.open_form(FormKind::Client, cx);
                }
                Go::NewProduct => {
                    this.open_form(FormKind::Product, cx);
                }
                Go::Fiscal => {
                    if let Some(i) = this.modules.iter().position(|m| m.id == "fiscal") {
                        this.select(i, cx);
                    }
                }
            });
            self._subs.push(sub);
            self.dashboard = Some(dash);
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
            page().child(editor.clone())
        } else if let Some(form) = &self.form {
            page().child(scroll("form-scroll").child(form.clone()))
        } else if let Some(dash) = &self.dashboard {
            page().child(dash.clone())
        } else if let Some(f) = &self.fiscal {
            page().child(f.clone())
        } else if let Some(t) = &self.till {
            page().child(t.clone())
        } else if module_id == "admin" {
            page()
                .child(title(&module_label, subtitle(module_id)))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            button(
                                "atab-users",
                                "Utilisateurs",
                                if self.admin_tab == 0 {
                                    Kind::Primary
                                } else {
                                    Kind::Secondary
                                },
                            )
                            .on_click(cx.listener(
                                |this, _e, _w, cx| {
                                    this.admin_tab = 0;
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button(
                                "atab-import",
                                "Importer mes données",
                                if self.admin_tab == 1 {
                                    Kind::Primary
                                } else {
                                    Kind::Secondary
                                },
                            )
                            .on_click(cx.listener(
                                |this, _e, _w, cx| {
                                    this.admin_tab = 1;
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button(
                                "atab-audit",
                                "Journal d'audit",
                                if self.admin_tab == 2 {
                                    Kind::Primary
                                } else {
                                    Kind::Secondary
                                },
                            )
                            .on_click(cx.listener(
                                |this, _e, _w, cx| {
                                    this.admin_tab = 2;
                                    if let Some(a) = &this.audit {
                                        a.update(cx, |a, cx| a.load(cx));
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button(
                                "atab-roles",
                                "Rôles",
                                if self.admin_tab == 3 {
                                    Kind::Primary
                                } else {
                                    Kind::Secondary
                                },
                            )
                            .on_click(cx.listener(
                                |this, _e, _w, cx| {
                                    this.admin_tab = 3;
                                    if let Some(r) = &this.roles {
                                        r.update(cx, |r, cx| r.load(cx));
                                    }
                                    cx.notify();
                                },
                            )),
                        ),
                )
                .child(scroll("admin-scroll").child(if self.admin_tab == 1 {
                    self.import
                        .clone()
                        .map(|e| e.into_any_element())
                        .unwrap_or_else(|| div().into_any_element())
                } else if self.admin_tab == 2 {
                    self.audit
                        .clone()
                        .map(|e| e.into_any_element())
                        .unwrap_or_else(|| div().into_any_element())
                } else if self.admin_tab == 3 {
                    self.roles
                        .clone()
                        .map(|e| e.into_any_element())
                        .unwrap_or_else(|| div().into_any_element())
                } else {
                    self.users
                        .clone()
                        .map(|e| e.into_any_element())
                        .unwrap_or_else(|| div().into_any_element())
                }))
        } else if let Some(d) = &self.docs {
            page()
                .child(header(
                    &module_label,
                    subtitle(module_id),
                    vec![
                        button("new-invoice", "+ Nouvelle facture", Kind::Primary)
                            .on_click(cx.listener(|this, _e, _w, cx| {
                                this.open_editor(EditorKind::Invoice, cx);
                            }))
                            .into_any_element(),
                        button("new-quote", "+ Nouveau devis", Kind::Secondary)
                            .on_click(cx.listener(|this, _e, _w, cx| {
                                this.open_editor(EditorKind::Quote, cx);
                            }))
                            .into_any_element(),
                    ],
                ))
                .child(d.clone())
        } else if let Some(p) = &self.purchases {
            page()
                .child(header(
                    &module_label,
                    subtitle(module_id),
                    vec![
                        button("new-po", "+ Commande fournisseur", Kind::Primary)
                            .on_click(cx.listener(|this, _e, _w, cx| {
                                this.open_editor(EditorKind::PurchaseOrder, cx);
                            }))
                            .into_any_element(),
                        button("new-supplier", "+ Nouveau fournisseur", Kind::Secondary)
                            .on_click(cx.listener(|this, _e, _w, cx| {
                                this.open_form(FormKind::Supplier, cx);
                            }))
                            .into_any_element(),
                        button("po-refresh", "Actualiser", Kind::Secondary)
                            .on_click(cx.listener(|this, _e, _w, cx| {
                                if let Some(p) = &this.purchases {
                                    p.update(cx, |p, cx| p.load(cx));
                                }
                            }))
                            .into_any_element(),
                    ],
                ))
                .child(p.clone())
        } else if let Some(f) = &self.finance {
            page()
                .child(header(&module_label, subtitle(module_id), vec![]))
                .child(f.clone())
        } else {
            let form_kind = self.entity_meta(module_id).map(|(fk, _)| fk);
            let mut actions: Vec<gpui::AnyElement> = Vec::new();
            if let Some(fk) = form_kind {
                actions.push(
                    button(
                        "new-entity",
                        match fk {
                            FormKind::Client => "+ Nouveau client",
                            FormKind::Supplier => "+ Nouveau fournisseur",
                            FormKind::Product => "+ Nouveau produit",
                        },
                        Kind::Primary,
                    )
                    .flex_shrink_0()
                    .on_click(cx.listener(move |this, _e, _w, cx| {
                        this.open_form(fk, cx);
                    }))
                    .into_any_element(),
                );
            }
            let has_list = self.list_path(module_id).is_some();
            if has_list {
                actions.push(
                    div()
                        .w(px(320.))
                        .child(self.search.clone())
                        .into_any_element(),
                );
                actions.push(
                    button("refresh", "Actualiser", Kind::Secondary)
                        .on_click(cx.listener(|this, _e, _w, cx| this.load(cx)))
                        .into_any_element(),
                );
            }
            if module_id == "reports" {
                actions.push(
                    button("print-report", "Imprimer", Kind::Secondary)
                        .on_click(cx.listener(|this, _e, _w, cx| this.print_grid(cx)))
                        .into_any_element(),
                );
            }
            let sel_bar = self.selection_bar(module_id, cx);
            page()
                .child(header(&module_label, subtitle(module_id), actions))
                .when(module_id == "tiers", |p| p.child(self.tiers_tabs(cx)))
                .when_some(sel_bar, |p, bar| p.child(bar))
                .child(self.render_grid(window, cx))
        };

        div()
            .size_full()
            .flex()
            .bg(rgb(c::bg()))
            .text_color(rgb(c::text()))
            .child(sidebar)
            .child(content)
    }
}
