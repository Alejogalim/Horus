//! Horus core: everything that is not the Tauri shell.
//!
//! Modules: [`vault`] (keys and header), [`store`] (SQLCipher and
//! migrations), [`domain`] (pages and their Yjs documents).

pub mod connectors;
pub mod domain;
mod error;
pub mod store;
pub mod vault;

pub use error::{Error, Result};
