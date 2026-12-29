//! The whole interface, in a window without a screen. One program, so that it links only once.

#![expect(clippy::unwrap_used, reason = "tests")]

mod avatars;
mod bisect;
mod blocks;
mod branches;
mod commit;
mod common;
mod details;
mod diff;
mod discard;
mod file;
mod graph_filter;
mod history;
mod hooks;
mod ignore;
mod large_files;
mod references;
mod reflog;
mod refresh;
mod remote;
mod search;
mod settings;
mod signing;
mod stage;
mod start;
mod stash;
mod submodules;
mod tabs;
mod templates;
mod undo;
mod window;
mod worktrees;
