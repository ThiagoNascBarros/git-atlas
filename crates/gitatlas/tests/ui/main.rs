//! The whole interface, in a window without a screen. One program, so that it links only once.

#![expect(clippy::unwrap_used, reason = "tests")]

mod arrange;
mod avatars;
mod blocks;
mod branches;
mod commit;
mod commits;
mod common;
mod compare;
mod conflicts;
mod details;
mod diff;
mod discard;
mod drag;
mod flow;
mod halfway;
mod history;
mod ignore;
mod merge;
mod rebase;
mod references;
mod refresh;
mod remake;
mod search;
mod settings;
mod stage;
mod start;
mod stash;
mod tabs;
mod tags;
mod templates;
mod tools;
mod undo;
mod window;
