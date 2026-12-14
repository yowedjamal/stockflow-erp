//! Brand identity: the single place to rename the product and draw its mark.
//! The mark is a stylized cowrie shell (cauris) — the historical West-African
//! currency — drawn from plain rounded divs, so it needs no image asset and
//! stays sharp at any size.

use gpui::{div, px, rgb, Div, ParentElement, Styled};

pub const APP_NAME: &str = "StockFlow";
pub const TAGLINE: &str = "Votre commerce, simplement";

const BLUE: u32 = 0x2563eb;

/// Cowrie on a `bg` tile: a horizontal shell ellipse with the central slit
/// in the tile color showing through.
fn cauris(size: f32, shell: u32, slit: u32, tile: u32) -> Div {
    div()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .rounded(px(size * 0.26))
        .bg(rgb(tile))
        .flex()
        .items_center()
        .justify_center()
        .child(
            // shell body
            div()
                .w(px(size * 0.74))
                .h(px(size * 0.52))
                .rounded(px(size * 0.26))
                .bg(rgb(shell))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    // the slit, slightly tapering illusion via two stacked bars
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(size * 0.015))
                        .child(
                            div()
                                .w(px(size * 0.05))
                                .h(px(size * 0.16))
                                .rounded(px(size * 0.025))
                                .bg(rgb(slit)),
                        )
                        .child(
                            div()
                                .w(px(size * 0.075))
                                .h(px(size * 0.14))
                                .rounded(px(size * 0.037))
                                .bg(rgb(slit)),
                        )
                        .child(
                            div()
                                .w(px(size * 0.05))
                                .h(px(size * 0.16))
                                .rounded(px(size * 0.025))
                                .bg(rgb(slit)),
                        ),
                ),
        )
}

/// Cowrie logo mark (white shell on blue tile), `size` pixels wide.
pub fn mark(size: f32) -> Div {
    cauris(size, 0xffffff, BLUE, BLUE)
}

/// Inverted mark for use on the blue brand gradient panel.
pub fn mark_inverse(size: f32) -> Div {
    cauris(size, BLUE, 0xffffff, 0xffffff)
}
