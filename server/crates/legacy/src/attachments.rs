use std::collections::HashSet;
use std::path::Path;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::http::{Error, Result, required};
use crate::store::field;
use domain::chat::Attachment;

const MAX_FILES: usize = 128;
const MAX_BYTES: usize = 8 * 1024 * 1024;

pub use infrastructure::chat::attachments::{deliver, save};

pub fn decode(input: &Value, allow: bool) -> Result<Vec<Attachment>> {
    let Some(input) = input.get("attachments") else {
        return Ok(vec![]);
    };
    let rows = input
        .as_array()
        .ok_or_else(|| Error::invalid("attachments must be an array"))?;
    if (!allow && !rows.is_empty()) || rows.len() > 6 {
        return Err(Error::invalid(
            "This conversation does not accept these attachments",
        ));
    }
    let mut attachments = vec![];
    let mut count = 0;
    let mut bytes = 0;
    for row in rows {
        let name = required(row, "name", 255)?;
        let kind = field(row, "kind");
        let files = row["files"]
            .as_array()
            .filter(|files| {
                (kind == "file" && files.len() == 1) || (kind == "folder" && !files.is_empty())
            })
            .ok_or_else(|| Error::invalid("Expected a file or a folder with files"))?;
        count += files.len();
        if count > MAX_FILES {
            return Err(Error::invalid("A message can attach up to 128 files"));
        }
        let mut found = HashSet::new();
        let mut decoded = vec![];
        for file in files {
            let path = required(file, "path", 4096)?;
            if !path.split('/').all(|part| {
                !matches!(part, "" | "." | ".." | ".git") && !part.contains(['\\', '\0'])
            }) || (kind == "file" && path.contains('/'))
                || !found.insert(path)
            {
                return Err(Error::invalid(
                    "Attachment paths must be unique relative paths",
                ));
            }
            let data = file["data"]
                .as_str()
                .ok_or_else(|| Error::invalid("Attachment is missing base64 data"))?;
            let data = STANDARD
                .decode(data)
                .map_err(|_| Error::invalid("Attachment contains invalid base64"))?;
            bytes += data.len();
            if bytes > MAX_BYTES {
                return Err(Error::invalid("Message attachments exceed 8 MiB"));
            }
            decoded.push((path.to_owned(), data));
        }
        let paths = found
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        for path in &paths {
            if Path::new(path)
                .ancestors()
                .skip(1)
                .any(|parent| parent.to_str().is_some_and(|name| paths.contains(name)))
            {
                return Err(Error::invalid(
                    "An attachment file conflicts with a folder path",
                ));
            }
        }
        attachments.push(Attachment {
            name: name.into(),
            kind: kind.into(),
            files: decoded,
        });
    }
    Ok(attachments)
}

pub fn parts(text: &str, attachments: &[Attachment]) -> Value {
    let mut parts = vec![];
    if !text.is_empty() {
        parts.push(json!({"type":"text","text":text}));
    }
    for (index, attachment) in attachments.iter().enumerate() {
        let size = attachment
            .files
            .iter()
            .map(|(_, bytes)| bytes.len())
            .sum::<usize>();
        parts.push(json!({"type":"attachment","index":index,"name":attachment.name,"kind":attachment.kind,"size":size}));
    }
    json!(parts)
}
