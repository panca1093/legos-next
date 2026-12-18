pub mod device;
pub mod identity;
pub mod pairing;
pub mod session;
pub mod workspace;
pub mod worktree;

use axum::http::{HeaderMap, HeaderValue, StatusCode};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::{Json, Request};
use serde_json::{Value, json};

pub type Result<T> = std::result::Result<T, Error>;
pub struct Error(
    pub StatusCode,
    pub &'static str,
    pub String,
    Option<Box<Value>>,
);

impl Error {
    pub fn new(status: StatusCode, code: &'static str, detail: impl Into<String>) -> Self {
        Self(status, code, detail.into(), None)
    }

    pub fn budget(card: &Value) -> Self {
        let mut error = Self::new(
            StatusCode::PAYMENT_REQUIRED,
            "budget_exhausted",
            format!(
                "{} reached its monthly budget. Raise the limit to resume.",
                card["name"].as_str().unwrap_or("This scope")
            ),
        );
        error.3 = Some(Box::new(json!({
            "scope":card["scope"],"scope_id":card["scope_id"],"unit":card["unit"],
            "limit":card["limit"],"spent":card["spent"],"resets_at":card["resets_at"]
        })));
        error
    }

    pub fn changed_on_disk(current: &Value) -> Self {
        let mut error = Self::new(
            StatusCode::CONFLICT,
            "changed_on_disk",
            "The identity file changed on disk",
        );
        error.3 = Some(Box::new(json!({"current":current})));
        error
    }

    pub fn invalid(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "validation_failed", detail)
    }

    pub fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "Resource not found")
    }

    pub fn conflict(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "invalid_transition", detail)
    }

    pub fn engine(detail: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_GATEWAY, "engine_error", detail)
    }

    pub(crate) fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Unexpected daemon error",
        )
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(fmt, "{}", self.2)
    }
}
impl std::fmt::Debug for Error {
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, fmt)
    }
}
impl std::error::Error for Error {}

macro_rules! internal_error {
    ($($ty:ty),+) => {$(
        impl From<$ty> for Error {
            fn from(_: $ty) -> Self { Self::internal() }
        }
    )+};
}
internal_error!(
    laravel::Error,
    laravel::db::sqlx::Error,
    serde_json::Error,
    std::io::Error
);

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let mut body = json!({"type":self.1,"title":self.1,"code":self.1,"status":self.0.as_u16(),"detail":self.2,"retryable":matches!(self.1, "engine_error" | "identity_unavailable")});
        if let (Some(body), Some(extra)) = (body.as_object_mut(), self.3)
            && let Value::Object(fields) = *extra
        {
            body.extend(fields);
        }
        (self.0, Json(body))
            .into_response()
            .with_header("content-type", "application/problem+json")
    }
}

pub fn body(req: &Request) -> Result<Value> {
    let data: Value = req
        .json()
        .map_err(|_| Error::invalid("Expected a JSON object"))?;
    if !data.is_object() {
        return Err(Error::invalid("Expected a JSON object"));
    }
    Ok(data)
}

pub fn required<'a>(data: &'a Value, key: &str, max: usize) -> Result<&'a str> {
    data[key]
        .as_str()
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.chars().count() <= max)
        .ok_or_else(|| Error::invalid(format!("{key} must contain 1–{max} characters")))
}

pub fn etag(version: i64) -> String {
    format!("\"{version}\"")
}

pub fn assert_etag(headers: &HeaderMap, version: i64) -> Result<()> {
    if headers
        .get("if-match")
        .and_then(|value| value.to_str().ok())
        != Some(etag(version).as_str())
    {
        return Err(Error::new(
            StatusCode::PRECONDITION_FAILED,
            "precondition_failed",
            "If-Match must match the current ETag",
        ));
    }
    Ok(())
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

pub fn snapshot(data: Value, head: i64, version: Option<i64>) -> Response {
    let mut res = json_response(StatusCode::OK, data);
    put_header(&mut res, "x-event-seq", head.to_string());
    if let Some(version) = version {
        put_header(&mut res, "etag", etag(version));
    }
    res
}

pub fn page(req: &Request) -> Result<(i64, i64, bool)> {
    let get_number = |key, default| {
        query(req, key).map_or(Ok(default), |v| {
            v.parse::<i64>()
                .map_err(|_| Error::invalid(format!("Invalid {key}")))
        })
    };
    let after = get_number("after_seq", 0)?;
    let limit = get_number("limit", 50)?;
    let latest = query(req, "latest").unwrap_or_default();
    if after < 0 || !(1..=200).contains(&limit) || !matches!(latest.as_str(), "" | "true" | "false")
    {
        return Err(Error::invalid("Invalid after_seq, limit or latest"));
    }
    Ok((after, limit, latest == "true"))
}

pub fn query(req: &Request, key: &str) -> Option<String> {
    url::form_urlencoded::parse(req.uri().query()?.as_bytes())
        .find_map(|(name, value)| (name == key).then(|| value.into_owned()))
}
