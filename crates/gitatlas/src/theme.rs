//! GitAtlas's light and dark themes. The values come from the design system: change them there first.

use std::sync::LazyLock;

use gitatlas_core::config::ThemeChoice;
use gpui_kit::{
    Anchor, App, Hsla, Pixels, Rems, Result, Window,
    component::{ActiveTheme as _, Theme, ThemeMode, ThemeRegistry},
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
        // Over the history and the line at the bottom, where there is nothing to press.
        theme.notification.placement = Anchor::BottomCenter;
        theme.notification.margins.bottom = px(44.);
    });
    Theme::sync_system_appearance(None, cx);
    size_text(cx);
    Ok(())
}

/// Changes the theme of every window.
pub fn apply(choice: ThemeChoice, window: &mut Window, cx: &mut App) {
    match choice {
        ThemeChoice::System => Theme::sync_system_appearance(Some(window), cx),
        ThemeChoice::Light => Theme::change(ThemeMode::Light, Some(window), cx),
        ThemeChoice::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
    }
    size_text(cx);
    cx.refresh_windows();
}

/// The kit sizes the whole interface relative to `font_size`, and a change of theme resets it.
fn size_text(cx: &mut App) {
    Theme::update(cx, |theme| {
        theme.font_size = px(BASE_SIZE);
        theme.mono_font_size = px(CODE_SIZE);
    });
}

/// An interface measure, in pixels at 100% scale. Grows with it.
pub fn ui(size: f32) -> Rems {
    rems(size / BASE_SIZE)
}

/// Like [`ui`], for things that only accept pixels.
pub fn ui_px(size: f32, cx: &App) -> Pixels {
    cx.theme().font_size * (size / BASE_SIZE)
}

/// The colors of the design system by what they mean. The kit's own components take theirs from
/// `gitatlas.json`, which has the same values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    /// Behind the panels, and the strip of tabs.
    pub window: Hsla,
    /// Where text is read: the graph, the differences and the fields.
    pub editor: Hsla,
    pub panel: Hsla,
    /// Buttons, menus and dialogs.
    pub raised: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    /// What is checked out.
    pub current: Hsla,
    pub border: Hsla,
    /// Around what can be typed in or clicked.
    pub control: Hsla,
    pub focus: Hsla,
    pub text: Hsla,
    pub secondary: Hsla,
    pub faint: Hsla,
    pub on_fill: Hsla,
    pub accent: Hsla,
    pub success: Hsla,
    pub info: Hsla,
    pub info_text: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub conflict: Hsla,
    /// Behind what a search found.
    pub found: Hsla,
    /// Behind the words that came or left, inside a line that changed.
    pub added_words: Hsla,
    pub removed_words: Hsla,
}

fn hex(value: u32) -> Hsla {
    gpui_kit::rgba(value).into()
}

static DARK: LazyLock<Colors> = LazyLock::new(|| Colors {
    window: hex(0x17151FFF),
    editor: hex(0x1B1925FF),
    panel: hex(0x221F2DFF),
    raised: hex(0x2C2838FF),
    hover: hex(0x2F2A3DFF),
    selected: hex(0x3A2F5CFF),
    current: hex(0x1D3843FF),
    border: hex(0x3A3448FF),
    control: hex(0x867E9BFF),
    focus: hex(0xBBA4FCFF),
    text: hex(0xF1EFF7FF),
    secondary: hex(0xB4AEC3FF),
    faint: hex(0xA79FB9FF),
    on_fill: hex(0x16102AFF),
    accent: hex(0xA78BFAFF),
    success: hex(0x4CC38AFF),
    info: hex(0x4FB8D6FF),
    info_text: hex(0x84D4EAFF),
    warning: hex(0xE7B850FF),
    danger: hex(0xF0716BFF),
    conflict: hex(0xEE8BC4FF),
    found: hex(0xE7B85047),
    added_words: hex(0x4CC38A52),
    removed_words: hex(0xF0716B52),
});

static LIGHT: LazyLock<Colors> = LazyLock::new(|| Colors {
    window: hex(0xE9E6F1FF),
    editor: hex(0xFCFBFEFF),
    panel: hex(0xF4F1F9FF),
    raised: hex(0xFFFFFFFF),
    hover: hex(0xE4DFEEFF),
    selected: hex(0xDDD2F7FF),
    current: hex(0xD3EDF4FF),
    border: hex(0xD3CCE0FF),
    control: hex(0x7C7490FF),
    focus: hex(0x6D3FD1FF),
    text: hex(0x1E1A27FF),
    secondary: hex(0x514A62FF),
    faint: hex(0x5D566FFF),
    on_fill: hex(0xFFFFFFFF),
    accent: hex(0x6D3FD1FF),
    success: hex(0x1A7446FF),
    info: hex(0x0F6F88FF),
    info_text: hex(0x0B5C72FF),
    warning: hex(0x7F5A00FF),
    danger: hex(0xBC2D28FF),
    conflict: hex(0xA02D7CFF),
    found: hex(0xC8910A42),
    added_words: hex(0x1A744642),
    removed_words: hex(0xBC2D2838),
});

/// The lines of the graph, in the order they get a color.
const LANES_DARK: [u32; 8] = [
    0xA78BFAFF, 0x4FC3DCFF, 0xE7B850FF, 0xF082B4FF, 0x5CC98FFF, 0x7AA5FFFF, 0xF2935FFF, 0xB7CF5EFF,
];
const LANES_LIGHT: [u32; 8] = [
    0x6D3FD1FF, 0x0E7690FF, 0x8C6200FF, 0xB52E77FF, 0x1C7A49FF, 0x2A5FC9FF, 0xB04A14FF, 0x5B6F10FF,
];

/// The color of a line of the graph. After the last one, it starts over.
pub fn lane_color(lane: usize, cx: &App) -> Hsla {
    let lanes = if is_dark(cx) { &LANES_DARK } else { &LANES_LIGHT };
    hex(lanes[lane % lanes.len()])
}

pub fn is_dark(cx: &App) -> bool {
    cx.theme().mode.is_dark()
}

pub fn colors(cx: &App) -> &'static Colors {
    if is_dark(cx) { &DARK } else { &LIGHT }
}
