//! What the old tests call of Composio.

pub use infrastructure::connections::composio::{clear_key, session_url, write_key};

pub async fn ensure_server(daemon: &std::sync::Arc<crate::Daemon>) -> domain::Result<String> {
    crate::mcp::cases(daemon.clone()).composio_server().await
}
