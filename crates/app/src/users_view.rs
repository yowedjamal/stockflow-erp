//! Administration — user list + create/edit/role/active flag + password
//! reset. Replaces the legacy UTILISATEUR/DROITS windows.

use crate::api::Client;
use crate::combo::Combo;
use crate::input::TextInput;
use crate::ui::{button, c, card, field, friendly_error, status_line, title, Kind};
use gpui::{
    div, px, rgb, AppContext, AsyncApp, Context, Entity, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    WeakEntity, Window,
};

#[derive(Clone)]
struct RolePick {
    id: String,
    label: String,
}

#[derive(Clone)]
struct UserRow {
    id: String,
    login: String,
    display_name: String,
    role_id: String,
    role_name: String,
    is_active: bool,
    is_supervisor: bool,
}

pub struct UsersView {
    client: Client,
    users: Vec<UserRow>,
    roles: Vec<RolePick>,
    selected: Option<usize>,
    creating: bool,
    // edit / create fields
    login_in: Entity<TextInput>,
    name_in: Entity<TextInput>,
    pass_in: Entity<TextInput>,
    role_combo: Entity<Combo>,
    status: String,
    busy: bool,
}

impl UsersView {
    pub fn new(client: Client, cx: &mut Context<Self>) -> Self {
        let view = UsersView {
            client,
            users: Vec::new(),
            roles: Vec::new(),
            selected: None,
            creating: false,
            login_in: cx.new(|cx| TextInput::new("ex. caissier1", cx)),
            name_in: cx.new(|cx| TextInput::new("ex. Awa Sossou", cx)),
            pass_in: cx.new(|cx| TextInput::new("8 caractères minimum", cx).masked(true)),
            role_combo: cx.new(|cx| Combo::new("Choisir un rôle…", cx)),
            status: String::new(),
            busy: false,
        };
        view.load(cx);
        view
    }

    pub fn load(&self, cx: &mut Context<Self>) {
        let api = self.client.clone();
        cx.spawn(
            async move |this: WeakEntity<UsersView>, cx: &mut AsyncApp| {
                let users = api.get("/users").await;
                let roles = api.get("/roles").await;
                this.update(cx, |this, cx| {
                    if let Ok(v) = users {
                        this.users = v
                            .as_array()
                            .cloned()
                            .unwrap_or_default()
                            .into_iter()
                            .filter_map(|u| {
                                Some(UserRow {
                                    id: u["id"].as_str()?.to_string(),
                                    login: u["login"].as_str()?.to_string(),
                                    display_name: u["display_name"].as_str()?.to_string(),
                                    role_id: u["role_id"].as_str()?.to_string(),
                                    role_name: u["role_name"].as_str().unwrap_or("—").to_string(),
                                    is_active: u["is_active"].as_i64().unwrap_or(1) != 0,
                                    is_supervisor: u["is_supervisor"].as_i64().unwrap_or(0) != 0,
                                })
                            })
                            .collect();
                    }
                    if let Ok(v) = roles {
                        this.roles = v
                            .as_array()
                            .cloned()
                            .unwrap_or_default()
                            .into_iter()
                            .filter_map(|r| {
                                Some(RolePick {
                                    id: r["id"].as_str()?.to_string(),
                                    label: r["name"].as_str()?.to_string(),
                                })
                            })
                            .collect();
                        let labels: Vec<String> =
                            this.roles.iter().map(|r| r.label.clone()).collect();
                        this.role_combo.update(cx, |c, cx| c.set_items(labels, cx));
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
        if let Some(u) = self.users.get(i) {
            self.name_in
                .update(cx, |t, cx| t.set_text(u.display_name.clone(), cx));
            self.login_in
                .update(cx, |t, cx| t.set_text(u.login.clone(), cx));
            let idx = self.roles.iter().position(|r| r.id == u.role_id);
            self.role_combo.update(cx, |c, cx| c.set_selected(idx, cx));
        }
        self.pass_in.update(cx, |t, cx| t.set_text("", cx));
        cx.notify();
    }

    fn start_create(&mut self, cx: &mut Context<Self>) {
        self.creating = true;
        self.selected = None;
        self.login_in.update(cx, |t, cx| t.set_text("", cx));
        self.name_in.update(cx, |t, cx| t.set_text("", cx));
        self.pass_in.update(cx, |t, cx| t.set_text("", cx));
        self.role_combo.update(cx, |c, cx| c.set_selected(None, cx));
        self.status = String::new();
        cx.notify();
    }

    fn fail(&mut self, msg: &str, cx: &mut Context<Self>) {
        self.status = format!("⚠ {msg}");
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let name = self.name_in.read(cx).text.trim().to_string();
        let pass = self.pass_in.read(cx).text.trim().to_string();
        let role = self
            .role_combo
            .read(cx)
            .selected()
            .and_then(|i| self.roles.get(i).cloned());

        if self.creating {
            let login = self.login_in.read(cx).text.trim().to_string();
            if login.is_empty() || name.is_empty() {
                return self.fail("Remplissez l'identifiant et le nom affiché.", cx);
            }
            if pass.len() < 8 {
                return self.fail("Le mot de passe doit contenir au moins 8 caractères.", cx);
            }
            let Some(role) = role else {
                return self.fail("Choisissez un rôle (Vendeur, Caissier…).", cx);
            };
            self.busy = true;
            self.status = "Création…".into();
            cx.notify();
            let api = self.client.clone();
            cx.spawn(
                async move |this: WeakEntity<UsersView>, cx: &mut AsyncApp| {
                    let r = api
                        .post(
                            "/users",
                            serde_json::json!({
                                "login": login, "display_name": name,
                                "password": pass, "role_id": role.id,
                            }),
                        )
                        .await;
                    this.update(cx, |this, cx| {
                        this.busy = false;
                        match r {
                            Ok(_) => {
                                this.status = "✓ Utilisateur créé.".into();
                                this.creating = false;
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
        } else if let Some(u) = self.selected.and_then(|i| self.users.get(i)) {
            let uid = u.id.clone();
            let active = u.is_active;
            if name.is_empty() {
                return self.fail("Le nom affiché ne peut pas être vide.", cx);
            }
            let Some(role) = role else {
                return self.fail("Choisissez un rôle.", cx);
            };
            self.busy = true;
            self.status = "Enregistrement…".into();
            cx.notify();
            let api = self.client.clone();
            cx.spawn(
                async move |this: WeakEntity<UsersView>, cx: &mut AsyncApp| {
                    let r = api
                        .put(
                            &format!("/users/{uid}"),
                            serde_json::json!({
                                "display_name": name,
                                "role_id": role.id,
                                "is_active": active,
                            }),
                        )
                        .await;
                    this.update(cx, |this, cx| {
                        this.busy = false;
                        this.status = match r {
                            Ok(_) => {
                                this.load(cx);
                                "✓ Modifications enregistrées.".into()
                            }
                            Err(e) => friendly_error(&e),
                        };
                        cx.notify();
                    })
                    .ok();
                },
            )
            .detach();
        }
    }

    fn toggle_active(&mut self, cx: &mut Context<Self>) {
        let Some(u) = self.selected.and_then(|i| self.users.get(i)) else {
            return;
        };
        let uid = u.id.clone();
        let new_active = !u.is_active;
        let name = u.display_name.clone();
        let role = u.role_id.clone();
        self.status = "En cours…".into();
        cx.notify();
        let api = self.client.clone();
        cx.spawn(
            async move |this: WeakEntity<UsersView>, cx: &mut AsyncApp| {
                let r = api
                    .put(
                        &format!("/users/{uid}"),
                        serde_json::json!({
                            "display_name": name,
                            "role_id": role,
                            "is_active": new_active,
                        }),
                    )
                    .await;
                this.update(cx, |this, cx| {
                    this.status = match r {
                        Ok(_) => {
                            this.load(cx);
                            if new_active {
                                "✓ Compte réactivé.".into()
                            } else {
                                "✓ Compte désactivé — il ne peut plus se connecter.".into()
                            }
                        }
                        Err(e) => friendly_error(&e),
                    };
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn reset_password(&mut self, cx: &mut Context<Self>) {
        let Some(u) = self.selected.and_then(|i| self.users.get(i)) else {
            return;
        };
        let pass = self.pass_in.read(cx).text.trim().to_string();
        if pass.len() < 8 {
            return self.fail(
                "Le nouveau mot de passe doit contenir au moins 8 caractères.",
                cx,
            );
        }
        let uid = u.id.clone();
        self.status = "En cours…".into();
        cx.notify();
        let api = self.client.clone();
        cx.spawn(
            async move |this: WeakEntity<UsersView>, cx: &mut AsyncApp| {
                let r = api
                    .post(
                        &format!("/users/{uid}/reset-password"),
                        serde_json::json!({"password": pass}),
                    )
                    .await;
                this.update(cx, |this, cx| {
                    this.status = match r {
                        Ok(_) => {
                            this.pass_in.update(cx, |t, cx| t.set_text("", cx));
                            "✓ Mot de passe réinitialisé.".into()
                        }
                        Err(e) => friendly_error(&e),
                    };
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }
}

impl Render for UsersView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // left: user list
        let mut list = div()
            .flex()
            .flex_col()
            .id("user-list")
            .overflow_y_scroll()
            .w(px(340.))
            .gap_1();
        for (i, u) in self.users.iter().enumerate() {
            let sel = self.selected == Some(i);
            list = list.child(
                div()
                    .id(SharedString::from(format!("u-{i}")))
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
                            .child(div().child(u.display_name.clone()))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(if u.is_active {
                                        c::ok()
                                    } else {
                                        c::danger()
                                    }))
                                    .child(if u.is_active { "Actif" } else { "Désactivé" }),
                            ),
                    )
                    .child(div().text_sm().text_color(rgb(c::muted())).child(format!(
                        "{}  ·  {}",
                        u.login,
                        if u.is_supervisor {
                            "Administrateur".to_string()
                        } else {
                            u.role_name.clone()
                        },
                    )))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| this.select(i, cx)),
                    ),
            );
        }

        // right: create or edit panel
        let mut pane = card().gap_3();
        if self.creating {
            pane = pane
                .child(title(
                    "Nouvel utilisateur",
                    Some("Il pourra se connecter dès sa création."),
                ))
                .child(field(
                    "Identifiant *",
                    Some("En minuscules, sans espace"),
                    self.login_in.clone(),
                ))
                .child(field("Nom affiché *", None, self.name_in.clone()))
                .child(field(
                    "Mot de passe provisoire *",
                    Some("8 caractères minimum — il pourra le changer ensuite"),
                    self.pass_in.clone(),
                ))
                .child(field(
                    "Rôle *",
                    Some("Le rôle définit les menus visibles"),
                    self.role_combo.clone(),
                ));
        } else if let Some(u) = self.selected.and_then(|i| self.users.get(i)) {
            let supervisor = u.is_supervisor;
            pane = pane
                .child(title(
                    &u.display_name,
                    Some(&format!("Identifiant : {}", u.login)),
                ))
                .child(field("Nom affiché", None, self.name_in.clone()));
            if !supervisor {
                pane = pane.child(field(
                    "Rôle",
                    Some("Détermine les menus visibles à la connexion"),
                    self.role_combo.clone(),
                ));
            } else {
                pane = pane.child(
                    div()
                        .text_sm()
                        .text_color(rgb(c::muted()))
                        .child("Administrateur : accès complet, non modifiable ici."),
                );
            }
            pane = pane
                .child(field(
                    "Réinitialiser le mot de passe",
                    Some("Tapez un nouveau mot de passe puis validez"),
                    self.pass_in.clone(),
                ))
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .flex_wrap()
                        .child(
                            button(
                                "u-save",
                                if self.busy {
                                    "En cours…"
                                } else {
                                    "Enregistrer"
                                },
                                Kind::Primary,
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| this.save(cx)),
                            ),
                        )
                        .child(
                            button("u-pass", "Réinitialiser le mot de passe", Kind::Secondary)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| this.reset_password(cx)),
                                ),
                        )
                        .child(
                            button(
                                "u-active",
                                if u.is_active {
                                    "Désactiver le compte"
                                } else {
                                    "Réactiver le compte"
                                },
                                if u.is_active {
                                    Kind::Danger
                                } else {
                                    Kind::Secondary
                                },
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _e, _w, cx| this.toggle_active(cx)),
                            ),
                        ),
                );
        } else {
            pane = pane.child(
                div()
                    .text_color(rgb(c::muted()))
                    .child("Cliquez sur un utilisateur pour le modifier, ou créez-en un nouveau."),
            );
        }
        if self.creating {
            pane = pane.child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        button(
                            "u-create",
                            if self.busy {
                                "Création…"
                            } else {
                                "Créer l'utilisateur"
                            },
                            Kind::Primary,
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| this.save(cx)),
                        ),
                    )
                    .child(
                        button("u-cancel", "Annuler", Kind::Secondary).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                this.creating = false;
                                this.status = String::new();
                                cx.notify();
                            }),
                        ),
                    ),
            );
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
                        button("new-user", "+ Nouvel utilisateur", Kind::Primary).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| this.start_create(cx)),
                        ),
                    )
                    .child(
                        button("u-refresh", "Actualiser", Kind::Secondary).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| this.load(cx)),
                        ),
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
                            .id("user-pane-scroll")
                            .flex_1()
                            .min_h(px(0.))
                            .overflow_y_scroll()
                            .child(pane),
                    ),
            )
    }
}
