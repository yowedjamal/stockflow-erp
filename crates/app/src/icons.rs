//! Embedded line icons (24x24 SVG, drawn as masks so they take the text color).

use std::borrow::Cow;

use gpui::{px, svg, AssetSource, Result, SharedString, Styled, Svg};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        fn bytes(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $name, ".svg") => Some(include_bytes!(concat!("../assets/icons/", $name, ".svg")).as_slice()),)*
                _ => None,
            }
        }
    };
}

icons!(
    "home",
    "catalog",
    "tiers",
    "sales",
    "pos",
    "payments",
    "stock",
    "purchasing",
    "finance",
    "fiscal",
    "reports",
    "admin",
    "sun",
    "moon",
    "logout",
    "mark",
);

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(bytes(path).map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// Icon for a module id (falls back to the admin sliders icon).
pub fn module_icon(id: &str, size: f32) -> Svg {
    let name = match id {
        "home" | "catalog" | "tiers" | "sales" | "pos" | "payments" | "stock" | "purchasing"
        | "finance" | "fiscal" | "reports" | "admin" => id,
        _ => "admin",
    };
    named(name, size)
}

pub fn named(name: &str, size: f32) -> Svg {
    svg()
        .path(SharedString::from(format!("icons/{name}.svg")))
        .size(px(size))
        .flex_none()
}
