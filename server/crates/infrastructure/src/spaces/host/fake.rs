//! A host for tests: says hello, can lose its connection, and writes down what it hears.

use std::path::Path;
use std::time::Duration;

use tokio::net::{UnixListener, UnixStream};
use tokio::sync::Notify;

use super::wire::{Reader, ToHost, ToServer, VERSION, send};

pub struct Fake {
    listener: UnixListener,
    lost: Notify,
}

impl Fake {
    pub fn at(socket: &Path) -> Self {
        Self {
            listener: UnixListener::bind(socket).unwrap(),
            lost: Notify::new(),
        }
    }

    async fn greet(&self) -> UnixStream {
        let (stream, _) = self.listener.accept().await.unwrap();
        let hello = ToServer::Hello { version: VERSION };
        send(&stream, &hello, None).await.unwrap();
        send(&stream, &ToServer::Ready, None).await.unwrap();
        stream
    }

    pub async fn lose(&self) {
        self.lost.notify_one();
    }

    /// What the server says on the connection after the lost one.
    pub async fn hear(&self) -> Vec<String> {
        let first = self.greet().await;
        self.lost.notified().await;
        drop(first);
        let next = tokio::time::timeout(Duration::from_secs(1), self.greet()).await;
        let Ok(stream) = next else {
            return vec![];
        };
        let (mut reader, mut heard) = (Reader::default(), vec![]);
        while let Ok(Some(message)) = reader.next::<ToHost>(&stream).await {
            heard.push(format!("{message:?}"));
            if matches!(message, ToHost::Bye) {
                break;
            }
        }
        heard
    }
}

pub async fn in_app<T>(body: impl Future<Output = T>) -> T {
    let app = laravel::prelude::Application::configure()
        .try_create()
        .expect("application");
    app.scope(async || body.await).await
}
