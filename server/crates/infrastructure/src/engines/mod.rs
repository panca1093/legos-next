//! Engines as programs: installing, starting, signing in, and what they report.

pub mod acp;
mod far;
pub mod install;
pub mod keys;
pub mod models;
mod programs;
mod redact;
pub mod session;
pub mod sign_in;
mod sqlite;
pub mod usage;

pub use programs::{EnginePrograms, is_installed};
pub use sqlite::save_probe;

/// Held by tests that change `PATH`, which all tests of this program share.
#[cfg(test)]
static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
