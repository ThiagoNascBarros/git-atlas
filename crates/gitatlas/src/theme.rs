//! GitAtlas's light and dark themes. The values come from the design system: change them there first.

use gpui_kit::{
    App, Rems, Result,
    component::{Theme, ThemeRegistry},
    px, rems,
};

const THEMES: &str = include_str!("../assets/themes/gitatlas.json");

const BASE_SIZE: f32 = 16.;
const CODE_SIZE: f32 = 13.;

/// Registers the themes and follows the system's appearance.
pub fn install(cx: &mut App) -> Result<()> {
    ThemeRegistry::global_mut(cx).load_themes_from_str(THEMES)?;
    let find = |name: &str, cx: &App| {
        let theme = ThemeRegistry::global(cx).themes().get(name).cloned();
        theme.ok_or_else(|| anyhow::anyhow!("tema ausente: {name}"))
    };
    let (light, dark) = (find("GitAtlas Claro", cx)?, find("GitAtlas Escuro", cx)?);
    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
    });
    Theme::sync_system_appearance(None, cx);
    Theme::update(cx, |theme| {
        // The kit sizes the whole interface relative to `font_size`.
        theme.font_size = px(BASE_SIZE);
        theme.mono_font_size = px(CODE_SIZE);
    });
    Ok(())
}

/// An interface measure, in pixels at 100% scale. Grows with it.
pub fn ui(size: f32) -> Rems {
    rems(size / BASE_SIZE)
}
