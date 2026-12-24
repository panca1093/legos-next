//! Taking secrets out of what an engine prints.

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+' | b'/' | b'=' | b'~')
}

fn is_env_value_byte(b: u8) -> bool {
    !b.is_ascii_whitespace() && !matches!(b, b'"' | b'\'' | b',' | b';' | b')' | b']' | b'}')
}

pub fn redact_secrets(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let rest = &input[i..];
        let at_word_start =
            i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');

        if at_word_start && rest.len() > 7 && bytes[i..i + 7].eq_ignore_ascii_case(b"bearer ") {
            let mut j = i + 7;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            let start = j;
            while j < bytes.len() && is_token_byte(bytes[j]) {
                j += 1;
            }
            if j > start {
                out.push_str(&input[i..start]);
                out.push_str("[REDACTED]");
                i = j;
                continue;
            }
        }

        if rest.starts_with("://") {
            let mut j = i + 3;
            while j < bytes.len()
                && !bytes[j].is_ascii_whitespace()
                && !matches!(
                    bytes[j],
                    b'/' | b'?' | b'#' | b'"' | b'\'' | b'@' | b'<' | b'>'
                )
            {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'@' && bytes[i + 3..j].contains(&b':') {
                out.push_str("://[redacted]@");
                i = j + 1;
                continue;
            }
        }

        let at_flag_start = i == 0
            || !(bytes[i - 1].is_ascii_alphanumeric()
                || bytes[i - 1] == b'_'
                || bytes[i - 1] == b'-');
        if at_flag_start
            && let Some(flag) = ["--api-key", "--token"].iter().find(|f| {
                rest.len() > f.len() && bytes[i..i + f.len()].eq_ignore_ascii_case(f.as_bytes())
            })
        {
            let k = i + flag.len();
            if bytes[k] == b'=' || bytes[k] == b' ' || bytes[k] == b'\t' {
                let mut v = k + 1;
                if bytes[k] != b'=' {
                    while v < bytes.len() && (bytes[v] == b' ' || bytes[v] == b'\t') {
                        v += 1;
                    }
                }
                let sep_end = v;
                let quote = if v < bytes.len() && matches!(bytes[v], b'"' | b'\'') {
                    let q = bytes[v];
                    v += 1;
                    Some(q)
                } else {
                    None
                };
                let val_start = v;
                if let Some(q) = quote {
                    while v < bytes.len() && bytes[v] != q && bytes[v] != b'\n' {
                        v += 1;
                    }
                    if v < bytes.len() && bytes[v] == q {
                        v += 1;
                    }
                } else if !input[v..].starts_with("--") {
                    while v < bytes.len() && is_env_value_byte(bytes[v]) {
                        v += 1;
                    }
                }
                if v > val_start {
                    out.push_str(&input[i..sep_end]);
                    out.push_str("[REDACTED]");
                    i = v;
                    continue;
                }
            }
        }

        if at_word_start
            && rest.len() >= 20
            && rest.starts_with("AKIA")
            && bytes[i + 4..i + 20]
                .iter()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            && (i + 20 == bytes.len()
                || !(bytes[i + 20].is_ascii_alphanumeric() || bytes[i + 20] == b'_'))
        {
            out.push_str("[REDACTED]");
            i += 20;
            continue;
        }

        if at_word_start
            && let Some(prefix) = ["sk-", "ghp_", "gho_", "xoxb-", "AIza"]
                .iter()
                .find(|p| rest.starts_with(**p))
        {
            let mut j = i + prefix.len();
            while j < bytes.len() && is_token_byte(bytes[j]) {
                j += 1;
            }
            if j > i + prefix.len() {
                out.push_str("[REDACTED]");
                i = j;
                continue;
            }
        }

        if at_word_start && (bytes[i].is_ascii_uppercase() || bytes[i] == b'_') {
            let mut k = i;
            while k < bytes.len()
                && (bytes[k].is_ascii_uppercase() || bytes[k].is_ascii_digit() || bytes[k] == b'_')
            {
                k += 1;
            }
            let key = &input[i..k];
            if k < bytes.len()
                && bytes[k] == b'='
                && (key.ends_with("_API_KEY")
                    || key.ends_with("_TOKEN")
                    || key.ends_with("_SECRET")
                    || key.ends_with("_PASSWORD")
                    || key == "API_KEY"
                    || key == "TOKEN"
                    || key == "SECRET"
                    || key == "PASSWORD")
            {
                let mut v = k + 1;
                let quote = if v < bytes.len() && matches!(bytes[v], b'"' | b'\'') {
                    let q = bytes[v];
                    v += 1;
                    Some(q)
                } else {
                    None
                };
                let val_start = v;
                if let Some(q) = quote {
                    while v < bytes.len() && bytes[v] != q && bytes[v] != b'\n' {
                        v += 1;
                    }
                    if v < bytes.len() && bytes[v] == q {
                        v += 1;
                    }
                } else {
                    while v < bytes.len() && is_env_value_byte(bytes[v]) {
                        v += 1;
                    }
                }
                if v > val_start {
                    out.push_str(&input[i..=k]);
                    out.push_str("[REDACTED]");
                    i = v;
                    continue;
                }
            }
        }

        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}
