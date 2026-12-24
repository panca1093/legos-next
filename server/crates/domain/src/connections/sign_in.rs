//! What is sealed during a sign-in, and what the sign-in server answers.

use serde::{Deserialize, Serialize};

/// How Studio is registered with a sign-in server. Sealed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Client {
    pub client_id: String,
    pub client_secret: Option<String>,
    pub redirect_uri: String,
}

/// Sealed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    /// Unix seconds.
    #[serde(default)]
    pub expires_at: i64,
}

/// What a token request answered.
pub struct Reply {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_in: Option<i64>,
}

impl Tokens {
    pub fn of(reply: Reply, previous_refresh: Option<String>, now: i64) -> Self {
        Self {
            access_token: reply.access_token,
            refresh_token: reply.refresh_token.or(previous_refresh),
            expires_at: now + reply.expires_in.unwrap_or(3600),
        }
    }
}

impl Client {
    /// The fields that every request to the token server starts with.
    pub fn form(&self) -> Vec<(&'static str, String)> {
        let mut form = vec![("client_id", self.client_id.clone())];
        if let Some(secret) = &self.client_secret {
            form.push(("client_secret", secret.clone()));
        }
        form
    }
}
