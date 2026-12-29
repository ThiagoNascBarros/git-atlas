//! The whole interface, in a window without a screen. One program, so that it links only once.

#![expect(clippy::unwrap_used, reason = "tests")]

mod accounts;
mod auto_fetch;
mod avatars;
mod blocks;
mod branches;
mod commit;
mod common;
mod create;
mod credentials;
mod details;
mod diff;
mod discard;
mod history;
mod ignore;
mod references;
mod refresh;
mod remote;
mod remotes;
mod search;
mod settings;
mod stage;
mod start;
mod stash;
mod tabs;
mod templates;
mod undo;
mod window;
