//! Application actions and shortcuts.

use gpui_kit::{App, KeyBinding, actions, component::input};

actions!(
    gitatlas,
    [
        OpenFolder,
        NewTab,
        CloseTab,
        NextTab,
        PreviousTab,
        OpenSettings,
        CloseSettings,
        FindCommit,
        Undo,
        Redo,
        PutAway,
        Switch,
        CreateBranch,
        CreateTag,
        Rename,
        Delete,
        Copy,
        Arrange,
        Join,
        NextConflict,
        PreviousConflict,
        Quit
    ]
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
        KeyBinding::new("ctrl-k", FindCommit, None),
        KeyBinding::new("ctrl-f", FindCommit, None),
        // With no context, these would come before the ones of the text fields.
        KeyBinding::new("ctrl-z", Undo, Some("Workspace")),
        KeyBinding::new("ctrl-shift-z", Redo, Some("Workspace")),
        KeyBinding::new("ctrl-shift-z", input::Redo, Some("Input")),
        KeyBinding::new("ctrl-shift-s", PutAway, Some("Workspace")),
        // From what is checked out, unless the keyboard is on something else.
        KeyBinding::new("ctrl-b", CreateBranch, Some("Workspace")),
        KeyBinding::new("ctrl-shift-t", CreateTag, Some("Workspace")),
        KeyBinding::new("enter", Switch, Some("References")),
        KeyBinding::new("f2", Rename, Some("References")),
        KeyBinding::new("delete", Delete, Some("References")),
        KeyBinding::new("ctrl-c", Copy, Some("References")),
        KeyBinding::new("ctrl-c", Copy, Some("History")),
        KeyBinding::new("f2", Rename, Some("History")),
        KeyBinding::new("ctrl-j", Join, Some("History")),
        KeyBinding::new("ctrl-shift-r", Arrange, Some("References")),
        KeyBinding::new("ctrl-shift-r", Arrange, Some("History")),
        KeyBinding::new("alt-down", NextConflict, Some("Conflicts")),
        KeyBinding::new("alt-up", PreviousConflict, Some("Conflicts")),
        KeyBinding::new("ctrl-q", Quit, None),
    ]);
}
