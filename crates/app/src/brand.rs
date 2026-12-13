//! Brand identity: the single place to rename the product and draw its mark.
//! The mark is built from plain rectangles (three rising bars = growth), so
//! it needs no image asset and stays sharp at any size.

use gpui::{div, px, rgb, Div, ParentElement, Styled};

pub const APP_NAME: &str = "best-erp";
pub const TAGLINE: &str = "Gérez votre commerce simplement";

/// Rounded-square logo mark, `size` pixels wide.
pub fn mark(size: f32) -> Div {
    let bar = |h: f32| {
        div()
            .w(px(size * 0.17))
            .h(px(size * h))
            .rounded(px(size * 0.05))
            .bg(gpui::white())
    };
    div()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.26))
        .bg(rgb(0x2563eb))
        .flex()
        .items_end()
        .justify_center()
        .gap(px(size * 0.07))
        .pb(px(size * 0.22))
        .child(bar(0.26))
        .child(bar(0.42))
        .child(bar(0.58))
}

/// Inverted mark (white tile, blue bars) for use on the blue brand gradient.
pub fn mark_inverse(size: f32) -> Div {
    let bar = |h: f32| {
        div()
            .w(px(size * 0.17))
            .h(px(size * h))
            .rounded(px(size * 0.05))
            .bg(rgb(0x2563eb))
    };
    div()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.26))
        .bg(gpui::white())
        .flex()
        .items_end()
        .justify_center()
        .gap(px(size * 0.07))
        .pb(px(size * 0.22))
        .child(bar(0.26))
        .child(bar(0.42))
        .child(bar(0.58))
}
