pub mod ports;

use domain::security::Device;
use domain::{Error, Kind, Result};

use ports::Devices;

/// The device a request comes from: the one login rule of the node.
pub async fn authenticate(devices: &impl Devices, token: Option<&str>) -> Result<Device> {
    let refused = || Error::new(Kind::Unauthenticated, "A valid device token is required");
    let token = token
        .filter(|token| !token.is_empty())
        .ok_or_else(refused)?;
    devices.with_token(token).await?.ok_or_else(refused)
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use super::*;

    struct Known;

    impl Devices for Known {
        async fn with_token(&self, token: &str) -> Result<Option<Device>> {
            Ok((token == "good").then(|| Device {
                id: "dev_1".into(),
                terminal: false,
            }))
        }
    }

    fn now<T>(future: impl Future<Output = T>) -> T {
        match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("the fake never waits"),
        }
    }

    #[test]
    fn only_a_known_token_logs_in() {
        for (token, want) in [
            (Some("good"), Ok("dev_1")),
            (Some("bad"), Err(Kind::Unauthenticated)),
            (Some(""), Err(Kind::Unauthenticated)),
            (None, Err(Kind::Unauthenticated)),
        ] {
            let got = now(authenticate(&Known, token));
            let got = got.as_ref().map(|d| d.id.as_str()).map_err(|e| e.kind);
            assert_eq!(got, want, "{token:?}");
        }
    }
}
