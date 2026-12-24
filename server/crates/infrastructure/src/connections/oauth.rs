//! The sign-in server of an MCP server: finding it, registering with it and asking it for tokens.

use std::path::PathBuf;
use std::time::Duration;

use application::connections::ports::{Fail, Found, SignInServer};
use base64::Engine as _;
use domain::Result;
use domain::connections::servers::Authority;
use domain::connections::sign_in::{Client, Reply, Tokens};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::Url;

use super::secrets;
use crate::db::internal;

/// The real sign-in server, and the secrets of this node.
pub struct OAuth(pub PathBuf);

impl OAuth {
    fn seal<T: serde::Serialize>(&self, purpose: &str, id: &str, value: &T) -> Result<String> {
        let text = serde_json::to_string(value).map_err(internal)?;
        secrets::seal(&self.0, &format!("{purpose}:{id}"), &text)
    }

    fn open<T: serde::de::DeserializeOwned>(
        &self,
        purpose: &str,
        id: &str,
        sealed: &str,
    ) -> Option<T> {
        let text = secrets::open(&self.0, &format!("{purpose}:{id}"), sealed).ok()?;
        serde_json::from_str(&text).ok()
    }
}

impl SignInServer for OAuth {
    async fn discover(&self, endpoint: &str) -> Result<std::result::Result<Found, Fail>> {
        Ok(discover(&http_client()?, endpoint).await)
    }

    async fn register(
        &self,
        found: &Found,
        redirect: &str,
    ) -> Result<std::result::Result<Client, Fail>> {
        Ok(register(
            &http_client()?,
            found.registration_endpoint.as_deref(),
            redirect,
        )
        .await)
    }

    async fn token(
        &self,
        endpoint: &str,
        form: &[(&'static str, String)],
    ) -> std::result::Result<Reply, String> {
        let http = http_client().map_err(|_| "network".to_owned())?;
        let value = token_call(&http, endpoint, form).await?;
        Ok(Reply {
            access_token: value["access_token"].as_str().map(Into::into),
            refresh_token: value["refresh_token"].as_str().map(Into::into),
            expires_in: value["expires_in"].as_i64(),
        })
    }

    async fn revoke(&self, endpoint: &str, form: &[(&'static str, String)]) {
        // best effort per RFC 7009: local sign-out proceeds even if the server cannot be reached
        if let Ok(http) = http_client() {
            let _ = token_call(&http, endpoint, form).await;
        }
    }

    fn authorization_url(
        &self,
        authority: &Authority,
        client_id: &str,
        redirect: &str,
        state: &str,
        verifier: &str,
    ) -> Result<String> {
        let mut url = Url::parse(&authority.authorization_endpoint).map_err(internal)?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", redirect)
            .append_pair("state", state)
            .append_pair("code_challenge", &self.digest(verifier))
            .append_pair("code_challenge_method", "S256")
            .append_pair("resource", &authority.resource);
        Ok(url.to_string())
    }

    fn random(&self, bytes: usize) -> Result<String> {
        let mut buf = vec![0_u8; bytes];
        getrandom::fill(&mut buf).map_err(internal)?;
        Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf))
    }

    fn digest(&self, value: &str) -> String {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(value.as_bytes()))
    }

    fn seal_client(&self, id: &str, client: &Client) -> Result<String> {
        self.seal("oauth_client", id, client)
    }
    fn open_client(&self, id: &str, sealed: &str) -> Option<Client> {
        self.open("oauth_client", id, sealed)
    }
    fn seal_tokens(&self, id: &str, tokens: &Tokens) -> Result<String> {
        self.seal("oauth_tokens", id, tokens)
    }
    fn open_tokens(&self, id: &str, sealed: &str) -> Option<Tokens> {
        self.open("oauth_tokens", id, sealed)
    }
    fn seal_verifier(&self, id: &str, verifier: &str) -> Result<String> {
        secrets::seal(&self.0, &format!("oauth_verifier:{id}"), verifier)
    }
    fn open_verifier(&self, id: &str, sealed: &str) -> Result<String> {
        secrets::open(&self.0, &format!("oauth_verifier:{id}"), sealed)
    }

    async fn one_renewal(&self) -> impl Send {
        static RENEW: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        RENEW.lock().await
    }
}

fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(internal)
}

// shortcut: no private-address check on discovered endpoints, add one before exposing the daemon beyond the owner's devices
fn secure(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let loopback = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    (url.scheme() == "https" || (url.scheme() == "http" && loopback)).then_some(url)
}

fn well_known(url: &Url, name: &str) -> String {
    let path = url.path().trim_end_matches('/');
    format!(
        "{}/.well-known/{name}{path}",
        url.origin().ascii_serialization()
    )
}

fn header_param(header: &str, name: &str) -> Option<String> {
    let rest = &header[header.find(&format!("{name}="))? + name.len() + 1..];
    match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().map(str::to_owned),
        None => rest.split([',', ' ']).next().map(str::to_owned),
    }
}

async fn fetch_json(http: &reqwest::Client, url: &str) -> std::result::Result<Option<Value>, Fail> {
    let unreachable = || Fail::Unreachable("Could not reach the sign-in server".into());
    let reply = http
        .get(url)
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|_| unreachable())?;
    if !reply.status().is_success() {
        return Ok(None);
    }
    let bytes = reply.bytes().await.map_err(|_| unreachable())?;
    Ok((bytes.len() <= 1 << 20)
        .then(|| serde_json::from_slice(&bytes).ok())
        .flatten())
}

async fn discover(http: &reqwest::Client, endpoint: &str) -> std::result::Result<Found, Fail> {
    let unsupported = |why: &str| Fail::Unsupported(why.to_owned());
    let endpoint =
        secure(endpoint).ok_or_else(|| unsupported("The server address must be https"))?;
    let probe = http
        .post(endpoint.as_str())
        .header("accept", "application/json, text/event-stream")
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"legos-studio","version":"0"}}}))
        .send()
        .await
        .map_err(|_| Fail::Unreachable("Could not reach the server".into()))?;
    let challenge = probe
        .headers()
        .get_all("www-authenticate")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|v| header_param(v, "resource_metadata"));
    let prm_url = challenge.unwrap_or_else(|| well_known(&endpoint, "oauth-protected-resource"));
    secure(&prm_url).ok_or_else(|| unsupported("Unsafe resource metadata address"))?;
    let prm = fetch_json(http, &prm_url)
        .await?
        .ok_or_else(|| unsupported("The server does not offer sign-in"))?;
    let resource = match prm["resource"].as_str() {
        Some(resource) => {
            if !Url::parse(resource).is_ok_and(|r| r.origin() == endpoint.origin()) {
                return Err(unsupported("Resource metadata does not match the server"));
            }
            resource.to_owned()
        }
        None => {
            let mut bare = endpoint.clone();
            bare.set_query(None);
            bare.set_fragment(None);
            bare.to_string()
        }
    };
    let issuer = prm["authorization_servers"][0]
        .as_str()
        .ok_or_else(|| unsupported("No authorization server listed"))?;
    let issuer_url =
        secure(issuer).ok_or_else(|| unsupported("Unsafe authorization server address"))?;
    let path = issuer_url.path().trim_end_matches('/');
    let origin = issuer_url.origin().ascii_serialization();
    let candidates = [
        format!("{origin}/.well-known/oauth-authorization-server{path}"),
        format!("{origin}/.well-known/openid-configuration{path}"),
        format!("{origin}{path}/.well-known/openid-configuration"),
    ];
    let mut found = None;
    for candidate in candidates {
        if let Some(md) = fetch_json(http, &candidate).await? {
            found = Some(md);
            break;
        }
    }
    let md = found.ok_or_else(|| unsupported("No authorization server metadata"))?;
    if md["issuer"].as_str().map(|i| i.trim_end_matches('/')) != Some(issuer.trim_end_matches('/'))
    {
        return Err(unsupported("Authorization server issuer does not match"));
    }
    let endpoint_of = |key: &str| {
        md[key]
            .as_str()
            .filter(|u| secure(u).is_some())
            .map(str::to_owned)
    };
    let (Some(authorization), Some(token)) = (
        endpoint_of("authorization_endpoint"),
        endpoint_of("token_endpoint"),
    ) else {
        return Err(unsupported("Authorization server endpoints are missing"));
    };
    let s256 = md["code_challenge_methods_supported"]
        .as_array()
        .is_some_and(|m| m.iter().any(|v| v == "S256"));
    if !s256 {
        return Err(unsupported("The server does not support PKCE S256"));
    }
    Ok(Found {
        registration_endpoint: endpoint_of("registration_endpoint"),
        authority: Authority {
            issuer: issuer.into(),
            authorization_endpoint: authorization,
            token_endpoint: token,
            revocation_endpoint: endpoint_of("revocation_endpoint"),
            resource,
        },
    })
}

async fn register(
    http: &reqwest::Client,
    registration_endpoint: Option<&str>,
    redirect: &str,
) -> std::result::Result<Client, Fail> {
    let unsupported = |why: &str| Fail::Unsupported(why.to_owned());
    let url = registration_endpoint
        .ok_or_else(|| unsupported("This server needs a pre-registered client"))?;
    let reply = http
        .post(url)
        .json(&json!({
            "client_name": "Legos Studio",
            "redirect_uris": [redirect],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        }))
        .send()
        .await
        .map_err(|_| Fail::Unreachable("Could not reach the sign-in server".into()))?;
    if !reply.status().is_success() {
        return Err(unsupported("Client registration was refused"));
    }
    let registered: Value = reply
        .json()
        .await
        .map_err(|_| unsupported("Invalid registration reply"))?;
    let client_id = registered["client_id"]
        .as_str()
        .ok_or_else(|| unsupported("Invalid registration reply"))?;
    Ok(Client {
        client_id: client_id.into(),
        client_secret: registered["client_secret"].as_str().map(Into::into),
        redirect_uri: redirect.into(),
    })
}

async fn token_call(
    http: &reqwest::Client,
    endpoint: &str,
    form: &[(&str, String)],
) -> std::result::Result<Value, String> {
    let encoded = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form.iter().map(|(k, v)| (*k, v.as_str())))
        .finish();
    let reply = http
        .post(endpoint)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .body(encoded)
        .send()
        .await
        .map_err(|_| "network".to_owned())?;
    let ok = reply.status().is_success();
    let value: Value = reply.json().await.map_err(|_| "server_error".to_owned())?;
    if !ok || !value["access_token"].is_string() {
        return Err(value["error"].as_str().unwrap_or("server_error").to_owned());
    }
    if value["token_type"]
        .as_str()
        .is_some_and(|t| !t.eq_ignore_ascii_case("bearer"))
    {
        return Err("unsupported_token_type".into());
    }
    Ok(value)
}
