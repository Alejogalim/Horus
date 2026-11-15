//! Horus core: everything that is not the Tauri shell.
//!
//! Modules: [`vault`] (keys and header), [`store`] (SQLCipher and
//! migrations), [`domain`] (pages and their Yjs documents), [`door`] (what
//! other apps may read, through MCP and the local HTTP API).

pub mod connectors;
pub mod domain;
pub mod door;
mod error;
pub mod projects;
pub mod store;
pub mod vault;

pub use error::{Error, Result};
