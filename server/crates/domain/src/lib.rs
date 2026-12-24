//! Data and rules. Only the standard library.

mod error;
pub mod memory;
pub mod ops;
pub mod security;

pub use error::{Error, Kind, Result};
