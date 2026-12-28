//! Application actions and shortcuts.

use gpui_kit::{App, KeyBinding, actions};

actions!(
    gitatlas,
    [OpenFolder, NewTab, CloseTab, NextTab, PreviousTab, OpenSettings, CloseSettings, Quit]
);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-o", OpenFolder, None),
        KeyBinding::new("ctrl-t", NewTab, None),
        KeyBinding::new("ctrl-w", CloseTab, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, None),
        KeyBinding::new("ctrl-,", OpenSettings, None),
        KeyBinding::new("escape", CloseSettings, Some("Settings")),
        KeyBinding::new("ctrl-q", Quit, None),
    ]);
}
