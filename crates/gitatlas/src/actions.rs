//! Application actions and shortcuts.

use gpui_kit::{App, KeyBinding, actions};

actions!(gitatlas, [OpenFolder, Quit]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-o", OpenFolder, None),
        KeyBinding::new("ctrl-q", Quit, None),
    ]);
}
