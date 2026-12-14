//! Brand identity: the single place to rename the product and draw its mark.
//! The mark is the Stockflow hexagon "S", shipped as a vector (`mark.svg`) so
//! it stays sharp at any size and can be tinted to any background.

use gpui::{div, px, rgb, Div, FontWeight, ParentElement, Styled};

pub const APP_NAME: &str = "Stockflow";
pub const TAGLINE: &str = "Votre commerce, simplement";

pub const BLUE: u32 = 0x005afd;
pub const NAVY: u32 = 0x011239;
const BLUE_ON_DARK: u32 = 0x7fb0ff;

fn tile(size: f32, bg: u32, fg: u32) -> Div {
    div()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.26))
        .bg(rgb(bg))
        .flex()
        .items_center()
        .justify_center()
        .child(crate::icons::named("mark", size * 0.62).text_color(rgb(fg)))
}

/// Logo mark (white hexagon on a blue tile), `size` pixels wide.
pub fn mark(size: f32) -> Div {
    tile(size, BLUE, 0xffffff)
}

/// Inverted mark for use on the blue brand gradient panel.
pub fn mark_inverse(size: f32) -> Div {
    tile(size, 0xffffff, BLUE)
}

/// Two-tone wordmark: "Stock" + "flow". `on_dark` swaps to light colors.
pub fn wordmark(size: f32, on_dark: bool) -> Div {
    let (stock, flow) = if on_dark {
        (0xffffff, BLUE_ON_DARK)
    } else {
        (NAVY, BLUE)
    };
    div()
        .flex()
        .text_size(px(size))
        .font_weight(FontWeight::BOLD)
        .child(div().text_color(rgb(stock)).child("Stock"))
        .child(div().text_color(rgb(flow)).child("flow"))
}
