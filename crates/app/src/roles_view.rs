//! Administration — granular role management: a checkbox matrix of
//! module × permission per role, plus custom role creation/deletion.

use crate::api::Client;
use crate::input::TextInput;
use crate::ui::{badge, button, c, card, field, friendly_error, status_line, title, Kind};
use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window,
};

const MODULES: &[(&str, &str)] = &[
    ("catalog", "Catalogue"),
    ("tiers", "Tiers"),
    ("sales", "Ventes"),
    ("pos", "Caisse / POS"),
    ("payments", "Règlements"),
    ("stock", "Stock"),
    ("purchasing", "Achats"),
    ("finance", "Finance"),
    ("fiscal", "Fiscalité"),
    ("reports", "États"),
    ("admin", "Administration"),
];

const PERMS: &[(&str, &str)] = &[
    ("read", "Lecture"),
    ("create", "Création"),
    ("update", "Modif."),
    ("delete", "Suppr."),
    ("print", "Impr."),
    ("validate", "Valid."),
    ("admin", "Admin"),
];

#[derive(Clone)]
struct RoleRow {
    id: String,
    name: String,
    description: String,
    users: i64,
}

pub struct RolesView {
    client: Client,
    roles: Vec<RoleRow>,
    selected: Option<usize>,
    /// grants[module_idx][perm_idx] — mirrors MODULES / PERMS order
    grants: [[bool; 7]; 11],
    dirty: bool,
    creating: bool,
    name_in: Entity<TextInput>,
    desc_in: Entity<TextInput>,
    status: String,
    busy: bool,
}

impl RolesView {
    pub fn new(client: Client, cx: &mut Context<Self>) -> Self {
        let view = RolesView {
            client,
            roles: Vec::new(),
            selected: None,
            grants: [[false; 7]; 11],
            dirty: false,
            creating: false,
            name_in: cx.new(|cx| TextInput::new("ex. Comptable", cx)),
            desc_in: cx.new(|cx| TextInput::new("ex. Consultation finance et états", cx)),
            status: String::new(),
            busy: false,
        };
        view.load(cx);
        view
    }

    pub fn load(&self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        cx.spawn(
            async move |this: WeakEntity<RolesView>, cx: &mut AsyncApp| {
                let roles = api.get("/roles").await;
                this.update(cx, |this, cx| {
                    if let Ok(v) = roles {
                        this.roles = v
                            .as_array()
                            .cloned()
                            .unwrap_or_default()
                            .into_iter()
                            .filter_map(|r| {
                                Some(RoleRow {
                                    id: r["id"].as_str()?.to_string(),
                                    name: r["name"].as_str()?.to_string(),
                                    description: r["description"]
                                        .as_str()
                                        .unwrap_or("")
                                        .to_string(),
                                    users: r["users"].as_i64().unwrap_or(0),
                                })
                            })
                            .collect();
                        if let Some(sel) = this.selected {
                            if sel >= this.roles.len() {
                                this.selected = None;
                                this.grants = [[false; 7]; 11];
                            }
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
        self.selected = Some(i);
        self.creating = false;
        self.dirty = false;
        self.status = String::new();
        let Some(role) = self.roles.get(i) else {
            return;
        };
        let rid = role.id.clone();
        let api = self.client.clone();
        cx.spawn(
            async move |this: WeakEntity<RolesView>, cx: &mut AsyncApp| {
                let r = api.get(&format!("/roles/{rid}/grants")).await;
                this.update(cx, |this, cx| {
                    this.grants = [[false; 7]; 11];
                    if let Ok(v) = r {
                        for g in v.as_array().cloned().unwrap_or_default() {
                            let module = g["module"].as_str().unwrap_or("");
                            let perms = g["permissions"].as_array().cloned().unwrap_or_default();
                            let Some(mi) = MODULES.iter().position(|(k, _)| *k == module) else {
                                continue;
                            };
                            for p in perms {
                                if let Some(ps) = p.as_str() {
                                    if let Some(pi) = PERMS.iter().position(|(k, _)| *k == ps) {
                                        this.grants[mi][pi] = true;
                                    }
                                }
                            }
                        }
                    }
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
        cx.notify();
    }

    fn start_create(&mut self, cx: &mut Context<Self>) {
        self.creating = true;
        self.selected = None;
        self.dirty = false;
        self.grants = [[false; 7]; 11];
        self.name_in.update(cx, |t, cx| t.set_text("", cx));
        self.desc_in.update(cx, |t, cx| t.set_text("", cx));
        self.status = "Nommez le rôle, cochez ses permissions, puis créez.".into();
        cx.notify();
    }

    fn fail(&mut self, msg: &str, cx: &mut Context<Self>) {
        self.status = format!("⚠ {msg}");
        cx.notify();
    }

    fn toggle(&mut self, mi: usize, pi: usize, cx: &mut Context<Self>) {
        self.grants[mi][pi] = !self.grants[mi][pi];
        self.dirty = true;
        cx.notify();
    }

    fn grants_payload(&self) -> serde_json::Value {
        let grants: Vec<serde_json::Value> = MODULES
            .iter()
            .enumerate()
            .filter_map(|(mi, (mkey, _))| {
                let perms: Vec<&str> = PERMS
                    .iter()
                    .enumerate()
                    .filter(|(pi, _)| self.grants[mi][*pi])
                    .map(|(_, (pkey, _))| *pkey)
                    .collect();
                (!perms.is_empty())
                    .then(|| serde_json::json!({"module": mkey, "permissions": perms}))
            })
            .collect();
        serde_json::Value::Array(grants)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let api = self.client.clone();
        let payload = self.grants_payload();

        if self.creating {
            let name = self.name_in.read(cx).text.trim().to_string();
            let desc = self.desc_in.read(cx).text.trim().to_string();
            if name.is_empty() {
                return self.fail("Donnez un nom au rôle.", cx);
            }
            self.busy = true;
            self.status = "Création…".into();
            cx.notify();
            cx.spawn(
                async move |this: WeakEntity<RolesView>, cx: &mut AsyncApp| {
                    let r = api
                        .post(
                            "/roles",
                            serde_json::json!({"name": name, "description": desc}),
                        )
                        .await;
                    let r = match r {
                        Ok(v) => {
                            let id = v["id"].as_str().unwrap_or("").to_string();
                            api.put(&format!("/roles/{id}/grants"), payload)
                                .await
                                .map(|_| id)
                        }
                        Err(e) => Err(e),
                    };
                    this.update(cx, |this, cx| {
                        this.busy = false;
                        match r {
                            Ok(id) => {
                                this.creating = false;
                                this.dirty = false;
                                this.status = "✓ Rôle créé.".into();
                                this.load(cx);
                                this.selected = this.roles.iter().position(|r| r.id == id);
                            }
                            Err(e) => this.status = friendly_error(&e),
                        }
                        cx.notify();
                    })
                    .ok();
                },
            )
            .detach();
        } else if let Some(role) = self.selected.and_then(|i| self.roles.get(i)) {
            let rid = role.id.clone();
            self.busy = true;
            self.status = "Enregistrement…".into();
            cx.notify();
            cx.spawn(async move |this: WeakEntity<RolesView>, cx: &mut AsyncApp| {
                let r = api.put(&format!("/roles/{rid}/grants"), payload).await;
                this.update(cx, |this, cx| {
                    this.busy = false;
                    match r {
                        Ok(_) => {
                            this.dirty = false;
                            this.status = "✓ Permissions enregistrées — actives à la prochaine connexion des utilisateurs.".into();
                        }
                        Err(e) => this.status = friendly_error(&e),
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    fn delete_role(&mut self, cx: &mut Context<Self>) {
        let Some(role) = self.selected.and_then(|i| self.roles.get(i)) else {
            return;
        };
        if role.users > 0 {
            return self.fail(
                "Des utilisateurs ont encore ce rôle — réaffectez-les d'abord.",
                cx,
            );
        }
        let rid = role.id.clone();
        self.busy = true;
        self.status = "Suppression…".into();
        cx.notify();
        let api = self.client.clone();
        cx.spawn(
            async move |this: WeakEntity<RolesView>, cx: &mut AsyncApp| {
                let r = api.del(&format!("/roles/{rid}")).await;
                this.update(cx, |this, cx| {
                    this.busy = false;
                    match r {
                        Ok(_) => {
                            this.selected = None;
                            this.grants = [[false; 7]; 11];
                            this.dirty = false;
                            this.status = "✓ Rôle supprimé.".into();
                            this.load(cx);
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
}

fn check_cell(
    id: SharedString,
    active: bool,
    on: impl Fn(&mut RolesView, &mut Context<RolesView>) + 'static,
    cx: &mut Context<RolesView>,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(26.))
        .h(px(26.))
        .mx_auto()
        .rounded_md()
        .border_1()
        .border_color(rgb(if active { c::accent() } else { c::border() }))
        .bg(rgb(if active { c::accent() } else { c::panel() }))
        .flex()
        .items_center()
        .justify_center()
        .text_sm()
        .text_color(gpui::white())
        .cursor_pointer()
        .child(if active { "✓" } else { "" })
        .on_click(cx.listener(move |this, _e, _w, cx| on(this, cx)))
}

impl Render for RolesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // left: role list
        let mut list = div()
            .flex()
            .flex_col()
            .id("role-list")
            .overflow_y_scroll()
            .w(px(340.))
            .gap_1();
        for (i, r) in self.roles.iter().enumerate() {
            let sel = self.selected == Some(i);
            list = list.child(
                div()
                    .id(SharedString::from(format!("r-{i}")))
                    .p_2()
                    .px_3()
                    .rounded_md()
                    .bg(if sel {
                        rgb(c::accent_dim())
                    } else if i % 2 == 0 {
                        rgb(c::row_a())
                    } else {
                        rgb(c::row_b())
                    })
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(div().child(r.name.clone()))
                            .child(badge(
                                &format!("{} util.", r.users),
                                if r.users > 0 {
                                    Kind::Primary
                                } else {
                                    Kind::Secondary
                                },
                            )),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(c::muted()))
                            .child(r.description.clone()),
                    )
                    .on_click(cx.listener(move |this, _e, _w, cx| this.select(i, cx))),
            );
        }

        // right: matrix or creation form
        let mut pane = card().gap_3();
        if self.creating {
            pane = pane
                .child(title(
                    "Nouveau rôle",
                    Some("Cochez les permissions puis créez — la matrice est enregistrée avec le rôle."),
                ))
                .child(field("Nom du rôle *", None, self.name_in.clone()))
                .child(field("Description", None, self.desc_in.clone()));
        } else if let Some(role) = self.selected.and_then(|i| self.roles.get(i)) {
            pane = pane.child(title(
                &role.name,
                Some(&format!(
                    "{} utilisateur(s) — les changements s'appliquent à leur prochaine connexion.",
                    role.users
                )),
            ));
        } else {
            pane = pane.child(
                div()
                    .text_color(rgb(c::muted()))
                    .child("Cliquez sur un rôle pour éditer sa matrice de permissions, ou créez-en un nouveau."),
            );
        }

        // checkbox matrix — visible for creation AND edition
        if self.creating || self.selected.is_some() {
            let mut grid = div().flex().flex_col().gap_1();
            // header row
            let mut head = div().flex().items_center();
            head = head.child(div().w(px(160.)).child(""));
            for (_, plabel) in PERMS {
                head = head.child(
                    div()
                        .w(px(78.))
                        .text_xs()
                        .text_color(rgb(c::muted()))
                        .text_center()
                        .child(*plabel),
                );
            }
            grid = grid.child(head);
            // module rows
            for (mi, (mkey, mlabel)) in MODULES.iter().enumerate() {
                let mut row = div()
                    .flex()
                    .items_center()
                    .py(px(3.))
                    .px_2()
                    .rounded_md()
                    .bg(rgb(if mi % 2 == 0 { c::row_a() } else { c::row_b() }));
                row = row.child(
                    div()
                        .w(px(160.))
                        .text_sm()
                        .child(*mlabel)
                        .id(SharedString::from(format!("ml-{mkey}"))),
                );
                for (pi, _) in PERMS.iter().enumerate() {
                    let active = self.grants[mi][pi];
                    row = row.child(div().w(px(78.)).child(check_cell(
                        SharedString::from(format!("g-{mi}-{pi}")),
                        active,
                        move |this, cx| this.toggle(mi, pi, cx),
                        cx,
                    )));
                }
                grid = grid.child(row);
            }
            pane = pane
                .child(div().id("g-wrap").overflow_x_scroll().child(grid))
                .child(
                div()
                    .text_xs()
                    .text_color(rgb(c::muted()))
                    .child("Valid. = certifier une facture DGI, valider un mouvement de stock, clôturer une caisse."),
            );
        }

        // action bar
        if self.creating {
            pane =
                pane.child(
                    div()
                        .flex()
                        .gap_3()
                        .child(
                            button(
                                "r-create",
                                if self.busy {
                                    "Création…"
                                } else {
                                    "Créer le rôle"
                                },
                                Kind::Primary,
                            )
                            .on_click(cx.listener(|this, _e, _w, cx| this.save(cx))),
                        )
                        .child(button("r-cancel", "Annuler", Kind::Secondary).on_click(
                            cx.listener(|this, _e, _w, cx| {
                                this.creating = false;
                                this.grants = [[false; 7]; 11];
                                this.status = String::new();
                                cx.notify();
                            }),
                        )),
                );
        } else if let Some(role) = self.selected.and_then(|i| self.roles.get(i)) {
            let mut bar = div().flex().gap_3().flex_wrap().child(
                button(
                    "r-save",
                    if self.busy {
                        "En cours…"
                    } else if self.dirty {
                        "Enregistrer les permissions"
                    } else {
                        "Aucune modification"
                    },
                    Kind::Primary,
                )
                .on_click(cx.listener(|this, _e, _w, cx| this.save(cx))),
            );
            if role.users == 0 {
                bar = bar.child(
                    button("r-del", "Supprimer ce rôle", Kind::Danger)
                        .on_click(cx.listener(|this, _e, _w, cx| this.delete_role(cx))),
                );
            }
            pane = pane.child(bar);
        }
        pane = pane.child(status_line(&self.status));

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .flex_wrap()
                    .child(
                        button("new-role", "+ Nouveau rôle", Kind::Primary)
                            .on_click(cx.listener(|this, _e, _w, cx| this.start_create(cx))),
                    )
                    .child(
                        button("r-refresh", "Actualiser", Kind::Secondary)
                            .on_click(cx.listener(|this, _e, _w, cx| this.load(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .flex_1()
                    .overflow_hidden()
                    .child(list)
                    .child(
                        div()
                            .flex_1()
                            .id("role-pane")
                            .overflow_y_scroll()
                            .child(pane),
                    ),
            )
    }
}
