//! Signing in to a server with OAuth, keeping the token fresh, and signing out.

use domain::connections::servers::{Pending, Server, SignIn, View};
use domain::connections::sign_in::{Client, Tokens};
use domain::connections::{conflict, invalid};
use domain::{Error, Result};

use super::ports::{Bearer, Event, Fail, Servers, SignInAdapters, SignInServer};
use crate::ports::{Database, Events, Moment, Transaction};

const PENDING_SECONDS: i64 = 600;
const REFRESH_SKEW: i64 = 60;

/// What the owner opens, and until when it works.
pub struct Started {
    pub authorization_url: String,
    pub expires_in: i64,
}

pub struct SignIns<S: SignInAdapters> {
    pub db: S::Db,
    pub server: S::Server,
    /// Where the browser returns to.
    pub redirect: String,
    /// Unix seconds.
    pub clock: fn() -> i64,
}

impl<S: SignInAdapters> SignIns<S> {
    async fn load(&self, id: &str) -> Option<Server> {
        let mut tx = self.db.read().await.ok()?;
        tx.server(id).await.ok().map(|(server, _)| server)
    }

    /// Changes one stored server in a transaction of its own, and returns it with its new version.
    async fn change(
        &self,
        id: &str,
        change: impl FnOnce(&mut Server) -> Result<()> + Send,
    ) -> Result<(Server, i64)> {
        let mut tx = self.db.begin().await?;
        let (mut server, version) = tx.server(id).await?;
        change(&mut server)?;
        tx.save_server(&server).await?;
        tx.commit().await?;
        Ok((server, version + 1))
    }

    /// The same, with the event of the change in the same transaction.
    async fn change_and_tell(
        &self,
        id: &str,
        change: impl FnOnce(&mut Server) + Send,
    ) -> Result<(View, i64, i64)> {
        let mut tx = self.db.begin().await?;
        let (mut server, version) = tx.server(id).await?;
        change(&mut server);
        tx.save_server(&server).await?;
        let view = server.view((self.clock)());
        tx.publish(&Event::ServerUpdated(Box::new(view.clone())))
            .await?;
        let head = tx.head().await?;
        tx.commit().await?;
        Ok((view, head, version + 1))
    }

    pub async fn start(&self, id: &str, redirect: &str) -> Result<Started> {
        let server = {
            let mut tx = self.db.read().await?;
            tx.server(id).await?.0
        };
        if !matches!(server.transport.as_str(), "http" | "sse") {
            return Err(conflict("Sign-in applies to HTTP and SSE servers"));
        }
        let old = server.sign_in.unwrap_or_default();
        let found = match self.server.discover(&server.endpoint).await? {
            Ok(found) => {
                let reusable = old
                    .client
                    .as_deref()
                    .and_then(|sealed| self.server.open_client(id, sealed))
                    .filter(|client| {
                        client.redirect_uri == redirect
                            && old.authority.as_ref().map(|a| &a.issuer)
                                == Some(&found.authority.issuer)
                    });
                match reusable {
                    Some(client) => Ok((found, client)),
                    None => self
                        .server
                        .register(&found, redirect)
                        .await?
                        .map(|client| (found, client)),
                }
            }
            Err(fail) => Err(fail),
        };
        let (found, client) = match found {
            Ok(found) => found,
            Err(fail) => {
                let (kind, message) = match fail {
                    Fail::Unreachable(m) => ("unreachable", m),
                    Fail::Unsupported(m) => ("unsupported", m),
                };
                self.change(id, |server| {
                    server.sign_in.get_or_insert_default().error = Some(kind.into());
                    Ok(())
                })
                .await?;
                return Err(conflict(message));
            }
        };
        let verifier = self.server.random(48)?;
        let state = format!("{id}.{}", self.server.random(24)?);
        let url = self.server.authorization_url(
            &found.authority,
            &client.client_id,
            redirect,
            &state,
            &verifier,
        )?;
        let sealed_client = self.server.seal_client(id, &client)?;
        let pending = Pending {
            state_hash: self.server.digest(&state),
            verifier: self.server.seal_verifier(id, &verifier)?,
            redirect_uri: redirect.into(),
            expires: (self.clock)() + PENDING_SECONDS,
        };
        self.change(id, |server| {
            let sign_in = server.sign_in.get_or_insert_default();
            sign_in.authority = Some(found.authority);
            sign_in.client = Some(sealed_client);
            sign_in.pending = Some(pending);
            sign_in.error = None;
            Ok(())
        })
        .await?;
        Ok(Started {
            authorization_url: url,
            expires_in: PENDING_SECONDS,
        })
    }

    /// Takes the pending sign-in of this state. It works once, also when it has expired.
    pub async fn take_pending(&self, id: &str, state: &str) -> Result<Pending> {
        let now = (self.clock)();
        let digest = self.server.digest(state);
        let mut taken = None;
        let mut expired = false;
        self.change(id, |server| {
            let sign_in = server.sign_in.get_or_insert_default();
            let Some(pending) = sign_in.pending.take() else {
                return Err(conflict("No sign-in is pending"));
            };
            // comparing digests of the random state leaks nothing useful about the state itself
            if digest != pending.state_hash {
                return Err(invalid("Unknown sign-in state"));
            }
            if pending.expires <= now {
                expired = true;
            } else {
                taken = Some(pending);
            }
            Ok(())
        })
        .await?;
        if expired {
            return Err(invalid("The sign-in expired; start it again"));
        }
        taken.ok_or_else(Error::internal)
    }

    /// Exchanges the code for tokens. Returns the server, the newest event and its version.
    pub async fn complete(&self, id: &str, state: &str, code: &str) -> Result<(View, i64, i64)> {
        let pending = self.take_pending(id, state).await?;
        let server = self.load(id).await.ok_or_else(Error::not_found)?;
        let sign_in = server.sign_in.ok_or_else(Error::internal)?;
        let client = sign_in
            .client
            .as_deref()
            .and_then(|sealed| self.server.open_client(id, sealed))
            .ok_or_else(Error::internal)?;
        let verifier = self.server.open_verifier(id, &pending.verifier)?;
        let authority = sign_in.authority.unwrap_or_default();
        let mut form = client.form();
        form.extend([
            ("grant_type", "authorization_code".to_owned()),
            ("code", code.to_owned()),
            ("redirect_uri", pending.redirect_uri),
            ("code_verifier", verifier),
            ("resource", authority.resource.clone()),
        ]);
        let reply = self
            .server
            .token(&authority.token_endpoint, &form)
            .await
            .map_err(|code| invalid(format!("The server refused the sign-in ({code})")))?;
        let tokens = Tokens::of(reply, None, (self.clock)());
        let sealed = self.server.seal_tokens(id, &tokens)?;
        self.change_and_tell(id, |server| {
            let sign_in = server.sign_in.get_or_insert_default();
            sign_in.tokens = Some(sealed);
            sign_in.lost = false;
            sign_in.error = None;
        })
        .await
    }

    pub async fn sign_out(&self, id: &str) -> Result<(View, i64, i64)> {
        let server = self.load(id).await.ok_or_else(Error::not_found)?;
        let sign_in = server.sign_in.unwrap_or_default();
        let tokens = self.tokens_of(id, &sign_in);
        let client = sign_in
            .client
            .as_deref()
            .and_then(|sealed| self.server.open_client(id, sealed));
        let endpoint = sign_in
            .authority
            .as_ref()
            .and_then(|a| a.revocation_endpoint.as_deref());
        if let (Some(tokens), Some(client), Some(endpoint)) = (tokens, client, endpoint) {
            let (token, hint) = match tokens.refresh_token {
                Some(refresh) => (refresh, "refresh_token"),
                None => (tokens.access_token.unwrap_or_default(), "access_token"),
            };
            let mut form = client.form();
            form.push(("token", token));
            form.push(("token_type_hint", hint.into()));
            self.server.revoke(endpoint, &form).await;
        }
        self.change_and_tell(id, |server| {
            let sign_in = server.sign_in.get_or_insert_default();
            sign_in.tokens = None;
            sign_in.pending = None;
            sign_in.lost = false;
        })
        .await
    }

    fn tokens_of(&self, id: &str, sign_in: &SignIn) -> Option<Tokens> {
        self.server.open_tokens(id, sign_in.tokens.as_deref()?)
    }

    async fn stored(&self, id: &str) -> Option<(SignIn, Tokens)> {
        let sign_in = self.load(id).await?.sign_in?;
        let tokens = self.tokens_of(id, &sign_in)?;
        Some((sign_in, tokens))
    }

    async fn lose(&self, id: &str) {
        let _ = self
            .change(id, |server| {
                let sign_in = server.sign_in.get_or_insert_default();
                sign_in.tokens = None;
                sign_in.lost = true;
                Ok(())
            })
            .await;
    }

    /// The access token to send, renewed when it is about to end.
    pub async fn renewed_bearer(&self, id: &str) -> Option<String> {
        let fresh = |tokens: &Tokens| tokens.expires_at > (self.clock)() + REFRESH_SKEW;
        let (_, tokens) = self.stored(id).await?;
        if fresh(&tokens) {
            return tokens.access_token;
        }
        let _renewing = self.server.one_renewal().await;
        let (sign_in, tokens) = self.stored(id).await?;
        if fresh(&tokens) {
            return tokens.access_token;
        }
        let Some(refresh) = tokens.refresh_token.clone() else {
            self.lose(id).await;
            return None;
        };
        let client: Client = self.server.open_client(id, sign_in.client.as_deref()?)?;
        let authority = sign_in.authority?;
        let mut form = client.form();
        form.push(("grant_type", "refresh_token".into()));
        form.push(("refresh_token", refresh.clone()));
        if !authority.resource.is_empty() {
            form.push(("resource", authority.resource));
        }
        match self.server.token(&authority.token_endpoint, &form).await {
            Ok(reply) => {
                let renewed = Tokens::of(reply, Some(refresh), (self.clock)());
                let sealed = self.server.seal_tokens(id, &renewed).ok()?;
                self.change(id, |server| {
                    server.sign_in.get_or_insert_default().tokens = Some(sealed);
                    Ok(())
                })
                .await
                .ok()?;
                renewed.access_token
            }
            Err(code)
                if matches!(
                    code.as_str(),
                    "invalid_grant" | "invalid_client" | "unauthorized_client"
                ) =>
            {
                self.lose(id).await;
                None
            }
            Err(_) if tokens.expires_at > (self.clock)() => tokens.access_token,
            Err(_) => None,
        }
    }
}

impl<S: SignInAdapters> Bearer for SignIns<S> {
    async fn bearer(&self, server: &str) -> Option<String> {
        self.renewed_bearer(server).await
    }
}
