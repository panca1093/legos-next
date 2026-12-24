//! What an engine may read and write through Studio.

use std::path::Path;

use serde_json::{Value, json};

use super::required;

pub async fn file_request(
    cwd: &Path,
    method: &str,
    params: &Value,
    read_only: bool,
) -> anyhow::Result<Value> {
    let root = tokio::fs::canonicalize(cwd).await?;
    let raw = Path::new(required(params, "path", 4096)?);
    let path = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        root.join(raw)
    };
    let writing = method == "fs/write_text_file";
    if writing && read_only {
        anyhow::bail!("write not allowed");
    }
    let path = match tokio::fs::canonicalize(&path).await {
        Ok(path) => path,
        Err(error) if writing && error.kind() == std::io::ErrorKind::NotFound => {
            if tokio::fs::symlink_metadata(&path).await.is_ok() {
                anyhow::bail!("unresolved symlink");
            }
            tokio::fs::canonicalize(
                path.parent()
                    .ok_or_else(|| anyhow::anyhow!("invalid path"))?,
            )
            .await?
            .join(
                path.file_name()
                    .ok_or_else(|| anyhow::anyhow!("invalid file name"))?,
            )
        }
        Err(error) => return Err(error.into()),
    };
    if !path.starts_with(&root)
        || path
            .strip_prefix(&root)?
            .components()
            .any(|component| component.as_os_str() == ".git")
    {
        anyhow::bail!("path outside workspace");
    }
    if writing {
        let content = params["content"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("missing content"))?;
        if content.len() > 1024 * 1024 {
            anyhow::bail!("file is too large");
        }
        if tokio::fs::metadata(&path)
            .await
            .is_ok_and(|value| !value.is_file())
        {
            anyhow::bail!("not a regular file");
        }
        tokio::fs::write(path, content).await?;
        return Ok(json!({}));
    }
    let info = tokio::fs::metadata(&path).await?;
    if !info.is_file() || info.len() > 1024 * 1024 {
        anyhow::bail!("not a supported text file");
    }
    let content = tokio::fs::read_to_string(path).await?;
    let start = params["line"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(1)
        .saturating_sub(1);
    let limit = params["limit"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(usize::MAX);
    if start == 0 && limit == usize::MAX {
        return Ok(json!({"content":content}));
    }
    Ok(json!({"content":content.split_inclusive('\n').skip(start).take(limit).collect::<String>()}))
}
