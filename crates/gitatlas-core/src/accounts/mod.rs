//! Accounts of GitHub, GitLab, Bitbucket and other servers, through SSH: a key for each one, and
//! `~/.ssh/config` telling which goes where. The private key never leaves the computer.

mod authorize;
mod computer;
mod error;
mod place;
mod ssh_config;
mod store;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
mod vault;

pub use authorize::{Authorizer, DeviceCode, Polled, Token};
pub use computer::{Computer, Key};
pub use error::AccountError;
pub use place::{Place, Site, is_published};
pub use store::{Account, AccountStore};
pub use vault::Vault;
