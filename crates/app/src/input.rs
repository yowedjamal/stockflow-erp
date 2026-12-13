//! Minimal text input — gpui ships no widgets, so fields are hand-rolled:
//! focus handle + key_down capture (chars, backspace, enter→Submit event).

use gpui::{
    div, rgb, Context, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, Render, Styled, Window,
};

/// Emitted when Enter is pressed while the input is focused.
pub struct Submit;

pub struct TextInput {
    pub text: String,
    placeholder: String,
    masked: bool,
    numeric: bool,
    focus: FocusHandle,
}

impl TextInput {
    pub fn new(placeholder: &str, cx: &mut Context<Self>) -> Self {
        TextInput {
            text: String::new(),
            placeholder: placeholder.to_string(),
            masked: false,
            numeric: false,
            focus: cx.focus_handle(),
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

    fn handle_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        match key {
            "enter" => cx.emit(Submit),
            "backspace" => {
                self.text.pop();
            }
            "tab" | "escape" | "shift" | "control" | "alt" => return,
            _ => {
                if let Some(ch) = &ev.keystroke.key_char {
                    for c in ch.chars() {
                        if !c.is_control()
                            && (!self.numeric || c.is_ascii_digit() || ".-".contains(c))
                        {
                            self.text.push(c);
                        }
                    }
                }
            }
        }
        cx.notify();
    }
}

impl EventEmitter<Submit> for TextInput {}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        let display = if self.text.is_empty() {
            self.placeholder.clone()
        } else if self.masked {
            "•".repeat(self.text.chars().count())
        } else {
            self.text.clone()
        };
        let content = if focused && !self.text.is_empty() {
            format!("{display}▏")
        } else if focused {
            "▏".to_string()
        } else {
            display
        };
        div()
            .track_focus(&self.focus)
            .w_full()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(rgb(0x1c2128))
            .border_1()
            .border_color(if focused {
                rgb(0x2f81f7)
            } else {
                rgb(0x30363d)
            })
            .text_color(if self.text.is_empty() {
                rgb(0x8b949e)
            } else {
                rgb(0xe6e6e6)
            })
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, window, _cx| {
                    window.focus(&this.focus);
                }),
            )
            .on_key_down(cx.listener(|this, ev, _w, cx| this.handle_key(ev, cx)))
            .child(content)
    }
}
