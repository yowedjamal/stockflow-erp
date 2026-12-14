//! Text input — gpui ships no widgets, so fields are hand-rolled:
//! focus handle + key_down capture. Supports Tab / Shift+Tab, Ctrl+V paste,
//! Ctrl+A (select all, next key replaces), Esc, Enter→Submit.

use gpui::{
    div, px, rgb, Context, EventEmitter, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Render, Styled, Window,
};

use crate::ui::c;

/// Emitted when Enter is pressed while the input is focused.
pub struct Submit;
/// Emitted when Escape is pressed while the input is focused.
pub struct Cancel;
/// Emitted after every edit of the text.
pub struct Changed;

pub struct TextInput {
    pub text: String,
    placeholder: String,
    masked: bool,
    numeric: bool,
    digits_only: bool,
    max_len: Option<usize>,
    select_all: bool,
    pub focus: FocusHandle,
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
            select_all: false,
            focus: cx.focus_handle().tab_stop(true),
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
        self.select_all = false;
        cx.notify();
    }

    fn accepts(&self, c: char) -> bool {
        if self.digits_only {
            return c.is_ascii_digit()
                && self.max_len.is_none_or(|m| self.text.chars().count() < m);
        }
        !c.is_control() && (!self.numeric || c.is_ascii_digit() || ".-".contains(c))
    }

    fn insert(&mut self, s: &str) {
        if self.select_all {
            self.text.clear();
            self.select_all = false;
        }
        for c in s.chars() {
            let c = if self.numeric && c == ',' { '.' } else { c };
            if self.accepts(c) {
                self.text.push(c);
            }
        }
    }

    fn handle_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        let key = ev.keystroke.key.as_str();
        let ctrl = m.control || m.platform;
        match key {
            "enter" => {
                cx.emit(Submit);
                return;
            }
            "escape" => {
                cx.emit(Cancel);
                return;
            }
            "tab" => {
                if m.shift {
                    window.focus_prev();
                } else {
                    window.focus_next();
                }
                return;
            }
            "backspace" => {
                if self.select_all {
                    self.text.clear();
                    self.select_all = false;
                } else {
                    self.text.pop();
                }
            }
            "a" if ctrl => self.select_all = !self.text.is_empty(),
            "v" if ctrl => {
                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.insert(t.lines().next().unwrap_or("").trim());
                }
            }
            "shift" | "control" | "alt" | "platform" => return,
            _ if ctrl => return,
            _ => {
                if let Some(ch) = &ev.keystroke.key_char {
                    self.insert(ch);
                }
            }
        }
        cx.emit(Changed);
        cx.notify();
    }
}

impl EventEmitter<Submit> for TextInput {}
impl EventEmitter<Cancel> for TextInput {}
impl EventEmitter<Changed> for TextInput {}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        let display = if self.masked {
            "•".repeat(self.text.chars().count())
        } else {
            self.text.clone()
        };
        let empty = self.text.is_empty();
        let shown = if empty && !focused {
            self.placeholder.clone()
        } else if focused && !self.select_all {
            format!("{display}▏")
        } else {
            display
        };
        div()
            .track_focus(&self.focus)
            .w_full()
            .min_h(px(42.))
            .px_3()
            .py_2()
            .rounded_lg()
            .bg(rgb(c::field()))
            .border_1()
            .border_color(rgb(if focused { c::accent() } else { c::border() }))
            .text_color(rgb(if empty { c::muted() } else { c::text() }))
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, window, _cx| {
                    window.focus(&this.focus);
                }),
            )
            .on_key_down(cx.listener(|this, ev, w, cx| this.handle_key(ev, w, cx)))
            .child(if self.select_all && !empty {
                div().bg(rgb(c::accent_dim())).child(shown)
            } else {
                div().child(shown)
            })
    }
}
