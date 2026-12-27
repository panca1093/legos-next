//! The login check, and the routes of devices, pairing and stream tickets.

use std::net::IpAddr;

use application::security::ports::{Adapters, Devices};
use application::security::{Newcomer, Security, Ticket, Welcome, authenticate};
use axum::http::{HeaderMap, StatusCode};
use domain::security::{Device, Paired};
use domain::{Error, Kind};
use laravel::http::{IntoResponse, Middleware, Next, Response};
use laravel::prelude::{Inject, Params, Request, Router};
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::http::{body, field, json_response, required, snapshot};

type Answer = std::result::Result<Response, ApiError>;

pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .filter(|token| !token.is_empty())
}

/// Put on the group of routes that need a device token.
pub struct RequireLogin<D>(pub D);

impl<D: Devices + 'static> Middleware for RequireLogin<D> {
    async fn handle(&self, mut request: Request, next: Next) -> laravel::Result<Response> {
        match authenticate(&self.0, bearer(request.headers())).await {
            Ok(device) => {
                request.extensions_mut().insert(device);
                Ok(next.run(request).await)
            }
            Err(error) => Ok(ApiError(error).into_response()),
        }
    }
}

/// The device that `RequireLogin` let through.
pub fn device(request: &Request) -> domain::Result<Device> {
    request
        .extension::<Device>()
        .cloned()
        .ok_or_else(|| Error::new(Kind::Unauthenticated, "A valid device token is required"))
}

pub fn origin_allowed(origin: &str) -> bool {
    matches!(
        origin,
        "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
    ) || url::Url::parse(origin).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
    })
}

fn host_port(entry: &str) -> Option<(String, Option<u16>)> {
    let url = url::Url::parse(&format!("http://{entry}")).ok()?;
    Some((url.host_str()?.to_owned(), url.port()))
}

/// The `Host` names a node answers to.
pub fn trusted_hosts(allowed_hosts: &[String], ip: IpAddr) -> Vec<String> {
    let mut hosts = vec!["127.0.0.1".to_owned(), "localhost".to_owned()];
    if !ip.is_loopback() {
        hosts.push(ip.to_string());
    }
    hosts.extend(
        allowed_hosts
            .iter()
            .filter_map(|entry| host_port(entry).map(|(host, _)| host)),
    );
    hosts
}

/// The pages that may call a node which listens on `ip` and `port`.
pub fn origin_ok(allowed_hosts: &[String], port: u16, ip: IpAddr, origin: &str) -> bool {
    if origin_allowed(origin) {
        return true;
    }
    let Ok(url) = url::Url::parse(origin) else {
        return false;
    };
    let (Some(host), true) = (url.host_str(), matches!(url.scheme(), "http" | "https")) else {
        return false;
    };
    let called = url.port_or_known_default();
    (!ip.is_loopback() && host == ip.to_string() && called == Some(port))
        || allowed_hosts.iter().any(|entry| {
            host_port(entry).is_some_and(|(h, p)| h == host && p.is_none_or(|p| Some(p) == called))
        })
}

pub fn is_desktop_origin(headers: &HeaderMap) -> bool {
    headers
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|origin| {
            matches!(
                origin,
                "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
            )
        })
}

pub fn is_local_peer(ip: std::net::IpAddr) -> bool {
    ip.is_loopback()
}

pub fn same_machine(headers: &HeaderMap) -> bool {
    let proxied = [
        "x-forwarded-for",
        "forwarded",
        "x-real-ip",
        "tailscale-user-login",
    ];
    if proxied.iter().any(|h| headers.contains_key(*h)) {
        return false;
    }
    let host_ok = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| url::Url::parse(&format!("http://{v}")).ok())
        .is_some_and(|url| matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")));
    let origin_ok = match headers.get("origin") {
        None => true,
        Some(value) => value.to_str().is_ok_and(origin_allowed),
    };
    host_ok && origin_ok
}

/// No device token: each checks a proof of its own.
pub fn public_routes<A: Adapters>(route: &mut Router) {
    route.post("/pair", pair::<A>);
    route.post("/pair/local", pair_local::<A>);
    route.post("/pair-requests", ask::<A>);
    route.get("/pair-requests/{request_id}", poll::<A>);
}

pub fn routes<A: Adapters>(route: &mut Router) {
    route.post("/pairing-codes", pairing_code::<A>);
    route.get("/devices", devices::<A>);
    route.delete("/devices/{id}", revoke::<A>);
    route.put("/devices/{id}/permissions", permissions::<A>);
    route.post("/stream-tickets", ticket::<A>);
    route.get("/pair-requests", requests::<A>);
    route.post("/pair-requests/{request_id}/approve", approve::<A>);
    route.post("/pair-requests/{request_id}/deny", deny::<A>);
}

/// `Device` of the contract.
#[derive(Serialize)]
pub struct DeviceResponse<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub platform: &'a str,
    pub permissions: &'a [&'a str],
    pub last_seen_at: Option<&'a str>,
    pub revoked_at: Option<&'a str>,
}

impl<'a> From<&'a Paired> for DeviceResponse<'a> {
    fn from(device: &'a Paired) -> Self {
        Self {
            id: &device.id,
            name: &device.name,
            platform: &device.platform,
            permissions: if device.terminal { &["terminal"] } else { &[] },
            last_seen_at: device.last_seen_at.as_deref(),
            revoked_at: device.revoked_at.as_deref(),
        }
    }
}

fn shown(device: &Paired) -> Value {
    json!(DeviceResponse::from(device))
}

fn newcomer(data: &Value) -> domain::Result<Newcomer<'_>> {
    Ok(Newcomer {
        name: required(data, "device_name", 64)?,
        platform: required(data, "platform", 16)?,
    })
}

fn welcomed(welcome: &Welcome) -> Response {
    json_response(
        StatusCode::CREATED,
        json!({"device":shown(&welcome.device),"token":welcome.token}),
    )
}

async fn pairing_code<A: Adapters>(security: Inject<Security<A>>, _req: Request) -> Answer {
    let code = security.pairing_code().await?;
    Ok(json_response(StatusCode::CREATED, json!(code)))
}

async fn pair<A: Adapters>(security: Inject<Security<A>>, req: Request) -> Answer {
    let data = body(&req)?;
    let welcome = security
        .pair(newcomer(&data)?, field(&data, "code"))
        .await?;
    Ok(welcomed(&welcome))
}

/// A request that did not come over the network, nor from a page of another site.
pub fn check_same_machine(req: &Request) -> domain::Result<()> {
    if !same_machine(req.headers()) || !is_local_peer(req.ip()) {
        let detail = "Local pairing needs a local Host and Origin";
        return Err(Error::new(Kind::Forbidden, detail));
    }
    Ok(())
}

async fn pair_local<A: Adapters>(security: Inject<Security<A>>, req: Request) -> Answer {
    check_same_machine(&req)?;
    let data = body(&req)?;
    let welcome = security
        .pair_local(newcomer(&data)?, field(&data, "token"))
        .await?;
    Ok(welcomed(&welcome))
}

async fn devices<A: Adapters>(security: Inject<Security<A>>, _req: Request) -> Answer {
    let (devices, head) = security.devices().await?;
    let items: Vec<Value> = devices.iter().map(shown).collect();
    let data = json!({"items":items,"next_cursor":null});
    Ok(snapshot(data, head, None))
}

async fn revoke<A: Adapters>(
    security: Inject<Security<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    security.revoke(bearer(req.headers()), &id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn permissions<A: Adapters>(
    security: Inject<Security<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let terminal = body(&req).and_then(|data| {
        data["terminal"]
            .as_bool()
            .ok_or_else(|| Error::new(Kind::Validation, "terminal must be a boolean"))
    });
    let device = security
        .permit_terminals(bearer(req.headers()), &id, terminal)
        .await?;
    Ok(json_response(StatusCode::OK, shown(&device)))
}

async fn ticket<A: Adapters>(security: Inject<Security<A>>, req: Request) -> Answer {
    let data = body(&req)?;
    let Ticket { ticket, expires_at } = match field(&data, "target") {
        "terminal" => {
            let terminal = required(&data, "terminal_id", 128);
            security
                .terminal_ticket(bearer(req.headers()), terminal)
                .await?
        }
        "stream" if data["terminal_id"].is_null() => security.stream_ticket(&device(&req)?).await?,
        _ => {
            let detail = "Expected target: stream or terminal";
            return Err(Error::new(Kind::Validation, detail).into());
        }
    };
    let data = json!({"ticket":ticket,"expires_at":expires_at});
    Ok(json_response(StatusCode::CREATED, data))
}

async fn ask<A: Adapters>(security: Inject<Security<A>>, req: Request) -> Answer {
    let data = body(&req)?;
    let asked = security.ask(newcomer(&data)?, req.ip()).await?;
    let request = &asked.request;
    Ok(json_response(
        StatusCode::CREATED,
        json!({"id":request.id,"secret":asked.secret,"code":request.code,"expires_at":request.expires_at}),
    ))
}

async fn requests<A: Adapters>(security: Inject<Security<A>>, req: Request) -> Answer {
    let (items, head) = security.requests(&device(&req)?).await?;
    let data = json!({"items":items,"next_cursor":null});
    Ok(snapshot(data, head, None))
}

async fn poll<A: Adapters>(
    security: Inject<Security<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    let secret = req.headers().get("x-pair-secret");
    let secret = secret.and_then(|value| value.to_str().ok());
    let (state, welcome) = security.poll(&id, secret.unwrap_or_default()).await?;
    let mut data = json!({"state":state.name()});
    if let Some(welcome) = welcome {
        data["token"] = json!(welcome.token);
        data["device"] = shown(&welcome.device);
    }
    Ok(json_response(StatusCode::OK, data))
}

async fn approve<A: Adapters>(
    security: Inject<Security<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    security.approve(&device(&req)?, &id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn deny<A: Adapters>(
    security: Inject<Security<A>>,
    Params(id): Params<String>,
    req: Request,
) -> Answer {
    security.deny(&device(&req)?, &id).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[cfg(test)]
mod tests {
    use domain::security::PairRequest;

    use super::*;
    use crate::contract::{keys, listed};

    #[test]
    fn devices_and_requests_have_the_fields_of_the_contract() {
        let device = Paired {
            id: String::new(),
            name: String::new(),
            platform: String::new(),
            terminal: true,
            last_seen_at: None,
            revoked_at: None,
        };
        let request = PairRequest {
            id: String::new(),
            device_name: String::new(),
            platform: String::new(),
            code: String::new(),
            requested_at: String::new(),
            expires_at: String::new(),
        };
        assert_eq!(keys(shown(&device)), listed(&["\n    Device:\n"]));
        assert_eq!(keys(request), listed(&["\n    PairRequest:\n"]));
    }
}
