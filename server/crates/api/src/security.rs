use application::security::authenticate;
use application::security::ports::Devices;
use axum::http::HeaderMap;
use domain::security::Device;
use domain::{Error, Kind};
use laravel::http::{IntoResponse, Middleware, Next, Response};
use laravel::prelude::Request;

use crate::error::ApiError;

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
