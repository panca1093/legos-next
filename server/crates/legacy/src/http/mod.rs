pub mod device;
pub mod identity;
pub mod pairing;
pub mod session;
pub mod workspace;
pub mod worktree;

use axum::http::{HeaderMap, StatusCode};
use domain::Kind;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::Request;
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

    pub fn budget(card: &domain::ops::Card) -> Self {
        let (detail, extra) = api::ops::exhausted(card);
        let mut error = Self::new(StatusCode::PAYMENT_REQUIRED, "budget_exhausted", detail);
        error.3 = Some(Box::new(extra));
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
        domain::Error::new(Kind::Validation, detail).into()
    }

    pub fn not_found() -> Self {
        domain::Error::not_found().into()
    }

    pub fn conflict(detail: impl Into<String>) -> Self {
        domain::Error::new(Kind::InvalidTransition, detail).into()
    }

    pub fn engine(detail: impl Into<String>) -> Self {
        domain::Error::new(Kind::Engine, detail).into()
    }

    pub(crate) fn internal() -> Self {
        domain::Error::internal().into()
    }
}

/// Errors of the new crates, for the code that has not moved yet.
impl From<domain::Error> for Error {
    fn from(error: domain::Error) -> Self {
        let (status, code) = api::error::status(error.kind);
        Self::new(status, code, error.detail)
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
        api::error::problem(self.0, self.1, &self.2, self.3.map(|extra| *extra))
    }
}

pub use api::http::{etag, json_response, put_header, query, snapshot};

pub fn body(req: &Request) -> Result<Value> {
    Ok(api::http::body(req)?)
}

pub fn required<'a>(data: &'a Value, key: &str, max: usize) -> Result<&'a str> {
    Ok(api::http::required(data, key, max)?)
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

pub fn page(req: &Request) -> Result<(i64, i64, bool)> {
    Ok(api::http::page(req)?)
}

pub fn timestamp(req: &Request, key: &str) -> Result<Option<String>> {
    Ok(api::http::timestamp(req, key)?)
}
