#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Validation,
    Unauthenticated,
    NotFound,
    InvalidTransition,
    Engine,
    /// The engine wants someone to sign in first.
    AuthRequired,
    Forbidden,
    PreconditionFailed,
    RateLimited,
    InvalidTicket,
    PreconditionRequired,
    IdentityUnavailable,
    KeychainUnavailable,
    EngineUnsupported,
    AlreadyAnswered,
    /// One key, two different requests.
    IdempotencyConflict,
    KeyRejected,
    Network,
    OutsideSpace,
    Unprocessable,
    FileUnavailable,
    UnsupportedPreview,
    ShuttingDown,
    ConfirmationRequired,
    Conflict,
    SourceAmbiguous,
    SourceDrift,
    DestinationConflict,
    CopyVerificationFailed,
    PlanInvalid,
    PlanStepLocked,
    SelfAssign,
    DepthExceeded,
    LimitReached,
    NoAgent,
    InvalidSpace,
    InvalidEngine,
    InvalidRepo,
    RepoRequired,
    RepoConflict,
    DraftDeclined,
    StaleDraft,
    NothingToContinue,
    DraftInvalid,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub kind: Kind,
    pub detail: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(kind: Kind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }

    pub fn not_found() -> Self {
        Self::new(Kind::NotFound, "Resource not found")
    }

    pub fn internal() -> Self {
        Self::new(Kind::Internal, "Unexpected daemon error")
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fmt.write_str(&self.detail)
    }
}

impl std::error::Error for Error {}
