//! Data and rules. Only the standard library.

pub mod agents;
pub mod chat;
pub mod connections;
pub mod engines;
mod error;
pub mod memory;
pub mod network;
pub mod ops;
pub mod security;
pub mod spaces;
pub mod stopping;
pub mod stream;
pub mod work;

pub use error::{Error, Kind, Result};
