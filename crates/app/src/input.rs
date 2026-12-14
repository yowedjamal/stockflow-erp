//! Text input — adapter over gpui-component's real InputState (cursor,
//! selection, native clipboard, context menu). Keeps the app's simple API:
//! `text` mirror, `masked`/`digits`/`numeric` options, Submit/Changed/Cancel
//! events. The inner widget is created lazily at first render, when a Window
//! is available.

use gpui::{
    AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Styled,
    Subscription, Window,
};
use gpui_component::input::{Input, InputEvent, InputState};

/// Emitted when Enter is pressed while the input is focused.
pub struct Submit;
/// Emitted when Escape is pressed while the input is focused.
pub struct Cancel;
/// Emitted after every edit of the text.
pub struct Changed;

pub struct TextInput {
    /// Current text — kept in sync with the inner widget.
    pub text: String,
    placeholder: String,
    masked: bool,
    numeric: bool,
    digits_only: bool,
    max_len: Option<usize>,
    /// Focus handle of the inner widget once created (dummy before).
    pub focus: FocusHandle,
    want_focus: bool,
    inner: Option<Entity<InputState>>,
    pending_set: Option<String>,
    _subs: Vec<Subscription>,
}

impl TextInput {
    pub fn new(placeholder: &str, cx: &mut Context<Self>) -> Self {
        TextInput {
            text: String::new(),
            placeholder: placeholder.to_string(),
            masked: false,
            numeric: false,
            digits_only: false,
            max_len: None,
            focus: cx.focus_handle().tab_stop(true),
            want_focus: false,
            inner: None,
            pending_set: None,
            _subs: Vec::new(),
        }
    }

    pub fn masked(mut self, masked: bool) -> Self {
        self.masked = masked;
        self
    }

    pub fn numeric(mut self, numeric: bool) -> Self {
        self.numeric = numeric;
        self
    }

    /// Only 0-9 accepted, at most max characters (IFU, phone numbers...).
    pub fn digits(mut self, max: usize) -> Self {
        self.digits_only = true;
        self.max_len = Some(max);
        self
    }

    pub fn set_text(&mut self, s: impl Into<String>, cx: &mut Context<Self>) {
        self.text = s.into();
        self.pending_set = Some(self.text.clone());
        cx.notify();
    }

    /// Focus on the next render — safe to call before the widget exists.
    pub fn request_focus(&mut self, cx: &mut Context<Self>) {
        self.want_focus = true;
        cx.notify();
    }

    fn sanitize(&self, v: &str) -> String {
        if self.digits_only {
            let mut s: String = v.chars().filter(|c| c.is_ascii_digit()).collect();
            if let Some(m) = self.max_len {
                s = s.chars().take(m).collect();
            }
            s
        } else if self.numeric {
            v.chars()
                .map(|c| if c == ',' { '.' } else { c })
                .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                .collect()
        } else {
            v.to_string()
        }
    }

    /// Creates the real widget on first render (needs a Window), wires events.
    fn ensure_inner(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(i) = &self.inner {
            return i.clone();
        }
        let masked = self.masked;
        let placeholder = self.placeholder.clone();
        let inner = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .masked(masked)
        });
        self.focus = inner.read(cx).focus_handle(cx);
        let sub = cx.subscribe(&inner, |this, state, ev: &InputEvent, cx| match ev {
            InputEvent::Change => {
                let v = state.read(cx).value().to_string();
                let clean = this.sanitize(&v);
                this.text = clean.clone();
                if clean != v {
                    // Reject unwanted characters on the next render pass.
                    this.pending_set = Some(clean);
                }
                cx.emit(Changed);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => cx.emit(Submit),
            _ => {}
        });
        self._subs.push(sub);
        self.inner = Some(inner.clone());
        inner
    }
}

impl EventEmitter<Submit> for TextInput {}
impl EventEmitter<Cancel> for TextInput {}
impl EventEmitter<Changed> for TextInput {}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let inner = self.ensure_inner(window, cx);
        if let Some(v) = self.pending_set.take() {
            inner.update(cx, |s, cx| s.set_value(v, window, cx));
        }
        if self.want_focus {
            self.want_focus = false;
            window.focus(&self.focus);
        }
        Input::new(&inner).w_full()
    }
}
