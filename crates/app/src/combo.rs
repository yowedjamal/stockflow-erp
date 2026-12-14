//! Searchable picker: click, type a few letters, click the match (or Enter).
//! Replaces ◀ ▶ cycling, which is unusable past a handful of entries.

use gpui::{
    deferred, div, px, rgb, AppContext, Context, Entity, EventEmitter, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled,
    Subscription, Window,
};

use crate::input::{Cancel, Changed, Submit, TextInput};
use crate::ui::c;

pub struct Picked(pub usize);

const MAX_SHOWN: usize = 8;

pub struct Combo {
    placeholder: String,
    items: Vec<String>,
    selected: Option<usize>,
    open: bool,
    open_up: bool,
    filter: Entity<TextInput>,
    _subs: Vec<Subscription>,
}

impl Combo {
    pub fn new(placeholder: &str, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| TextInput::new("Tapez pour chercher…", cx));
        let subs = vec![
            cx.subscribe(&filter, |this, _e, _s: &Submit, cx| {
                if let Some(&i) = this.matches(cx).first() {
                    this.pick(i, cx);
                }
            }),
            cx.subscribe(&filter, |this, _e, _s: &Cancel, cx| {
                this.open = false;
                cx.notify();
            }),
            cx.subscribe(&filter, |_this, _e, _s: &Changed, cx| cx.notify()),
        ];
        Combo {
            placeholder: placeholder.to_string(),
            items: Vec::new(),
            selected: None,
            open: false,
            open_up: false,
            filter,
            _subs: subs,
        }
    }

    pub fn set_items(&mut self, items: Vec<String>, cx: &mut Context<Self>) {
        self.items = items;
        if self.selected.is_some_and(|i| i >= self.items.len()) {
            self.selected = None;
        }
        cx.notify();
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Preselect an item without emitting (e.g. editing an existing record).
    pub fn set_selected(&mut self, i: Option<usize>, cx: &mut Context<Self>) {
        self.selected = i.filter(|&i| i < self.items.len());
        cx.notify();
    }

    fn matches(&self, cx: &Context<Self>) -> Vec<usize> {
        let q = self.filter.read(cx).text.to_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();
        self.items
            .iter()
            .enumerate()
            .filter(|(_, it)| {
                let l = it.to_lowercase();
                words.iter().all(|w| l.contains(w))
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn pick(&mut self, i: usize, cx: &mut Context<Self>) {
        self.selected = Some(i);
        self.open = false;
        cx.emit(Picked(i));
        cx.notify();
    }
}

impl EventEmitter<Picked> for Combo {}

impl Render for Combo {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = self
            .selected
            .and_then(|i| self.items.get(i).cloned())
            .unwrap_or_else(|| self.placeholder.clone());
        let has = self.selected.is_some();
        let trigger = div()
            .id("combo-trigger")
            .w_full()
            .min_h(px(42.))
            .px_3()
            .py_2()
            .flex()
            .justify_between()
            .items_center()
            .rounded_lg()
            .bg(rgb(c::field()))
            .border_1()
            .border_color(rgb(if self.open { c::accent() } else { c::border() }))
            .text_color(rgb(if has { c::text() } else { c::muted() }))
            .cursor_pointer()
            .child(div().overflow_hidden().child(label))
            .child(div().text_color(rgb(c::muted())).child("▾"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, window, cx| {
                    this.open = !this.open;
                    if this.open {
                        // Not enough room below the trigger → open upward.
                        let below = window.viewport_size().height - e.position.y;
                        this.open_up = below < px(430.);
                        this.filter.update(cx, |f, cx| f.request_focus(cx));
                    }
                    cx.notify();
                }),
            );

        let mut root = div().relative().w_full().child(trigger);
        if self.open {
            let m = self.matches(cx);
            let mut list = div()
                .id("combo-list")
                .absolute()
                .left_0()
                .w_full()
                .min_w(px(280.))
                .max_h(px(360.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded_md()
                .bg(rgb(c::panel()))
                .border_1()
                .border_color(rgb(c::accent()))
                .occlude()
                .child(self.filter.clone());
            list = if self.open_up {
                list.bottom(px(44.))
            } else {
                list.top(px(44.))
            };
            if m.is_empty() {
                list = list.child(
                    div()
                        .p_2()
                        .text_color(rgb(c::muted()))
                        .child("Aucun résultat. Essayez un autre mot."),
                );
            }
            for &i in m.iter().take(MAX_SHOWN) {
                list = list.child(
                    div()
                        .id(("combo-item", i))
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(c::accent_dim())))
                        .child(self.items[i].clone())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _e, _w, cx| this.pick(i, cx)),
                        ),
                );
            }
            if m.len() > MAX_SHOWN {
                list = list.child(div().px_3().text_xs().text_color(rgb(c::muted())).child(
                    format!(
                        "{} autres résultats — tapez plus de lettres pour préciser",
                        m.len() - MAX_SHOWN
                    ),
                ));
            }
            root = root.child(deferred(list).with_priority(1));
        }
        root
    }
}
