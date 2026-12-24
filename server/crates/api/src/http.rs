//! Reading a request and writing an answer.

use axum::http::{HeaderValue, StatusCode};
use domain::{Error, Kind, Result};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Json, Request};
use serde_json::Value;

fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::Validation, detail)
}

pub fn body(req: &Request) -> Result<Value> {
    let data: Value = req.json().map_err(|_| invalid("Expected a JSON object"))?;
    if !data.is_object() {
        return Err(invalid("Expected a JSON object"));
    }
    Ok(data)
}

/// The text of a field, empty when it is missing or not text.
pub fn field<'a>(data: &'a Value, key: &str) -> &'a str {
    data[key].as_str().unwrap_or("")
}

pub fn required<'a>(data: &'a Value, key: &str, max: usize) -> Result<&'a str> {
    data[key]
        .as_str()
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.chars().count() <= max)
        .ok_or_else(|| invalid(format!("{key} must contain 1–{max} characters")))
}

pub fn query(req: &Request, key: &str) -> Option<String> {
    url::form_urlencoded::parse(req.uri().query()?.as_bytes())
        .find_map(|(name, value)| (name == key).then(|| value.into_owned()))
}

pub fn etag(version: i64) -> String {
    format!("\"{version}\"")
}

/// The version that `If-Match` names, if it is written exactly as an ETag.
pub fn if_match(req: &Request) -> Option<i64> {
    let tag = req.headers().get("if-match")?.to_str().ok()?;
    let version = tag.strip_prefix('"')?.strip_suffix('"')?.parse().ok()?;
    (etag(version) == tag).then_some(version)
}

pub fn put_header(res: &mut Response, name: &'static str, value: String) {
    if let Ok(value) = HeaderValue::from_str(&value) {
        res.headers_mut().insert(name, value);
    }
}

pub fn json_response(status: StatusCode, data: Value) -> Response {
    if status == StatusCode::NO_CONTENT {
        return status.into_response();
    }
    (status, Json(data)).into_response()
}

/// An answer that says up to which event it was read.
pub fn snapshot(data: Value, head: i64, version: Option<i64>) -> Response {
    let mut res = json_response(StatusCode::OK, data);
    put_header(&mut res, "x-event-seq", head.to_string());
    if let Some(version) = version {
        put_header(&mut res, "etag", etag(version));
    }
    res
}
