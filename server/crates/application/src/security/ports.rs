use std::future::Future;

use domain::Result;
use domain::security::Device;

pub trait Devices: Send + Sync {
    /// The device that holds this token and is not revoked.
    fn with_token(&self, token: &str) -> impl Future<Output = Result<Option<Device>>> + Send;
}
