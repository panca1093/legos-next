//! Use cases, and the interfaces they call outward through.

pub mod agents;
pub mod chat;
pub mod connections;
pub mod engines;
pub mod memory;
pub mod ops;
pub mod ports;
pub mod security;
pub mod spaces;
pub mod work;

use domain::{Error, Kind, Result};

/// Refuses a change that was made to another version than the stored one.
fn require_version(expected: Option<i64>, version: i64) -> Result<()> {
    if expected != Some(version) {
        return Err(Error::new(
            Kind::PreconditionFailed,
            "If-Match must match the current ETag",
        ));
    }
    Ok(())
}
