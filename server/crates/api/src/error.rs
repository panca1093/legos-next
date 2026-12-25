use axum::http::StatusCode;
use domain::Kind;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::Json;
use serde_json::{Value, json};

/// The status and code of each kind of error.
pub fn status(kind: Kind) -> (StatusCode, &'static str) {
    match kind {
        Kind::Validation => (StatusCode::BAD_REQUEST, "validation_failed"),
        Kind::Unauthenticated => (StatusCode::UNAUTHORIZED, "unauthenticated"),
        Kind::NotFound => (StatusCode::NOT_FOUND, "not_found"),
        Kind::InvalidTransition => (StatusCode::CONFLICT, "invalid_transition"),
        Kind::Engine => (StatusCode::BAD_GATEWAY, "engine_error"),
        Kind::AuthRequired => (StatusCode::BAD_GATEWAY, "auth_required"),
        Kind::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
        Kind::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
        Kind::RateLimited => (StatusCode::TOO_MANY_REQUESTS, "rate_limited"),
        Kind::InvalidTicket => (StatusCode::UNAUTHORIZED, "invalid_ticket"),
        Kind::PreconditionRequired => (StatusCode::PRECONDITION_REQUIRED, "precondition_required"),
        Kind::IdentityUnavailable => (StatusCode::SERVICE_UNAVAILABLE, "identity_unavailable"),
        Kind::KeychainUnavailable => (StatusCode::SERVICE_UNAVAILABLE, "keychain_unavailable"),
        Kind::EngineUnsupported => (StatusCode::UNPROCESSABLE_ENTITY, "engine_unsupported"),
        Kind::IdempotencyConflict => (StatusCode::CONFLICT, "idempotency_conflict"),
        Kind::AlreadyAnswered => (StatusCode::CONFLICT, "already_answered"),
        Kind::KeyRejected => (StatusCode::UNPROCESSABLE_ENTITY, "api_key_rejected"),
        Kind::Network => (StatusCode::SERVICE_UNAVAILABLE, "network_error"),
        Kind::OutsideSpace => (StatusCode::UNPROCESSABLE_ENTITY, "outside_space"),
        Kind::Unprocessable => (StatusCode::UNPROCESSABLE_ENTITY, "validation_failed"),
        Kind::FileUnavailable => (StatusCode::UNPROCESSABLE_ENTITY, "file_unavailable"),
        Kind::UnsupportedPreview => (StatusCode::UNPROCESSABLE_ENTITY, "unsupported_preview"),
        Kind::ShuttingDown => (StatusCode::SERVICE_UNAVAILABLE, "shutting_down"),
        Kind::ConfirmationRequired => (StatusCode::CONFLICT, "confirmation_required"),
        Kind::Conflict => (StatusCode::CONFLICT, "conflict"),
        Kind::SourceAmbiguous => (StatusCode::CONFLICT, "source_ambiguous"),
        Kind::SourceDrift => (StatusCode::CONFLICT, "source_drift"),
        Kind::DestinationConflict => (StatusCode::CONFLICT, "destination_conflict"),
        Kind::CopyVerificationFailed => (StatusCode::CONFLICT, "copy_verification_failed"),
        Kind::PreconditionFailed => (StatusCode::PRECONDITION_FAILED, "precondition_failed"),
        Kind::PlanInvalid => (StatusCode::UNPROCESSABLE_ENTITY, "plan_invalid"),
        Kind::DraftInvalid => (StatusCode::UNPROCESSABLE_ENTITY, "draft_invalid"),
        Kind::PlanStepLocked => (StatusCode::CONFLICT, "plan_step_locked"),
        Kind::SelfAssign => (StatusCode::UNPROCESSABLE_ENTITY, "self_assign"),
        Kind::DepthExceeded => (StatusCode::UNPROCESSABLE_ENTITY, "depth_exceeded"),
        Kind::LimitReached => (StatusCode::CONFLICT, "limit_reached"),
        Kind::NoAgent => (StatusCode::CONFLICT, "no_agent"),
        Kind::InvalidSpace => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_space"),
        Kind::InvalidEngine => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_engine"),
        Kind::InvalidRepo => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_repo"),
        Kind::RepoRequired => (StatusCode::UNPROCESSABLE_ENTITY, "repo_required"),
        Kind::RepoConflict => (StatusCode::CONFLICT, "repo_conflict"),
        Kind::DraftDeclined => (StatusCode::CONFLICT, "draft_declined"),
        Kind::StaleDraft => (StatusCode::CONFLICT, "stale_draft"),
        Kind::NothingToContinue => (StatusCode::CONFLICT, "nothing_to_continue"),
    }
}

/// An `application/problem+json` answer; the fields of `extra` are added to the body.
pub fn problem(status: StatusCode, code: &str, detail: &str, extra: Option<Value>) -> Response {
    let mut body = json!({"type":code,"title":code,"code":code,"status":status.as_u16(),"detail":detail,"retryable":matches!(code, "engine_error" | "identity_unavailable")});
    if let (Some(body), Some(Value::Object(fields))) = (body.as_object_mut(), extra) {
        body.extend(fields);
    }
    (status, Json(body))
        .into_response()
        .with_header("content-type", "application/problem+json")
}

/// A use case's error as an answer.
pub struct ApiError(pub domain::Error);

impl From<domain::Error> for ApiError {
    fn from(error: domain::Error) -> Self {
        Self(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code) = status(self.0.kind);
        problem(status, code, &self.0.detail, None)
    }
}
