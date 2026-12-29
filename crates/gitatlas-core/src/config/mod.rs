//! What the app remembers about the user, in the folders the system has for it.

mod dirs;
mod layout;
mod recent;
mod session;
mod settings;
mod startup;
mod templates;

pub use dirs::AppDirs;
pub use layout::{ClosedGroups, Layout};
pub use recent::{RecentEntry, RecentStore};
pub use session::Session;
pub use settings::{AutoFetch, Settings, ThemeChoice};
pub use startup::Startup;
pub use templates::{Template, Templates};
