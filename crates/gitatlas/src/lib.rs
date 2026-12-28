//! GitAtlas's interface, in GPUI.

pub mod actions;
pub mod assets;
pub mod text;
pub mod theme;
pub mod views;
pub mod workspace;

use gpui_kit::{App, Result};

/// Sets up the kit, fonts and themes. Must come before opening windows.
pub fn init(cx: &mut App) -> Result<()> {
    gpui_kit::init(cx);
    gpui_kit::component::set_locale("pt-BR");
    actions::bind_keys(cx);
    assets::load_fonts(cx)?;
    theme::install(cx)
}
