//! Searchable picker — adapter over gpui-component's Select widget
//! (positioned dropdown, built-in search, keyboard navigation). Keeps the
//! app's simple API: `set_items`, `selected()`, `set_selected`, emits `Picked`.
//! The inner widget is created lazily at first render, when a Window exists.

use gpui::{
    AppContext, Context, Entity, EventEmitter, IntoElement, Render, Styled, Subscription, Window,
};
use gpui_component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_component::IndexPath;

pub struct Picked(pub usize);

pub struct Combo {
    placeholder: String,
    items: Vec<String>,
    selected: Option<usize>,
    inner: Option<Entity<SelectState<SearchableVec<String>>>>,
    pending: Option<(Vec<String>, Option<usize>)>,
    _subs: Vec<Subscription>,
}

impl Combo {
    pub fn new(placeholder: &str, _cx: &mut Context<Self>) -> Self {
        Combo {
            placeholder: placeholder.to_string(),
            items: Vec::new(),
            selected: None,
            inner: None,
            pending: None,
            _subs: Vec::new(),
        }
    }

    pub fn set_items(&mut self, items: Vec<String>, cx: &mut Context<Self>) {
        self.items = items;
        if self.selected.is_some_and(|i| i >= self.items.len()) {
            self.selected = None;
        }
        self.pending = Some((self.items.clone(), self.selected));
        cx.notify();
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Preselect an item without emitting (e.g. editing an existing record).
    pub fn set_selected(&mut self, i: Option<usize>, cx: &mut Context<Self>) {
        self.selected = i.filter(|&i| i < self.items.len());
        self.pending = Some((self.items.clone(), self.selected));
        cx.notify();
    }

    fn ensure_inner(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SelectState<SearchableVec<String>>> {
        if let Some(i) = &self.inner {
            return i.clone();
        }
        let items = SearchableVec::new(self.items.clone());
        let selected = self.selected.map(IndexPath::new);
        let inner = cx.new(|cx| SelectState::new(items, selected, window, cx).searchable(true));
        let sub = cx.subscribe(
            &inner,
            |this, _s, ev: &SelectEvent<SearchableVec<String>>, cx| {
                if let SelectEvent::Confirm(Some(v)) = ev {
                    if let Some(i) = this.items.iter().position(|it| it == v) {
                        this.selected = Some(i);
                        cx.emit(Picked(i));
                        cx.notify();
                    }
                }
            },
        );
        self._subs.push(sub);
        self.inner = Some(inner.clone());
        inner
    }
}

impl EventEmitter<Picked> for Combo {}

impl Render for Combo {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let inner = self.ensure_inner(window, cx);
        if let Some((items, selected)) = self.pending.take() {
            inner.update(cx, |s, cx| {
                s.set_items(SearchableVec::new(items), window, cx);
                s.set_selected_index(selected.map(IndexPath::new), window, cx);
            });
        }
        Select::new(&inner)
            .placeholder(self.placeholder.clone())
            .search_placeholder("Tapez pour chercher…")
            .w_full()
    }
}
