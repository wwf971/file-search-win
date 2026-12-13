//! The core of File Search (doc/fsch_core.md): folders indexed and searched, queries bookmarked.
//! Every capability is an api (`api.rs`); the window and the command line are its clients.

pub mod api;
pub mod bookmark;
pub mod client;
pub mod config;
pub mod drive;
pub mod index;
pub mod local_api;
pub mod ntfs;
pub mod query;
pub mod search;
pub mod tree;
pub mod util;
pub mod walk;

/// the error of an answer: rust-common's (`{ code, message }`)
pub mod error {
    pub use common_error::*;
}
