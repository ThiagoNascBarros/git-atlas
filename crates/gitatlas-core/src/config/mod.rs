//! What the app remembers about the user, in the folders the system has for it.

mod dirs;
mod layout;
mod recent;
mod session;
mod settings;
mod startup;

pub use dirs::AppDirs;
pub use layout::{ClosedGroups, Layout};
pub use recent::{RecentEntry, RecentStore};
pub use session::Session;
pub use settings::{Settings, ThemeChoice};
pub use startup::Startup;
