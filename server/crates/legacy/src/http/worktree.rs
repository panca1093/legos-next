//! What old code calls of worktrees.

use crate::{Daemon, http::Result, spaces};

pub async fn cleanup_delivered(_daemon: &Daemon, id: &str, force: bool) -> Result<()> {
    let cases = spaces::current().await?;
    Ok(cases.cleanup_delivered(id, force).await?)
}
