//! What the app remembers about the user, in the folders the system has for it.

mod dirs;
mod layout;
mod settings;
mod startup;

pub use dirs::AppDirs;
pub use layout::Layout;
pub use settings::{Settings, ThemeChoice};
pub use startup::Startup;
