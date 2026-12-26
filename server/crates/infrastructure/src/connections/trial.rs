//! The one turn of a skill test, over ACP.

use std::path::{Path, PathBuf};
use std::time::Duration;

use application::connections::trial::{Answer, Opened, Runner};
use domain::engines::Engine;
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use crate::db::internal;
use crate::engines::acp;

pub struct EngineRunner;

pub struct Turn {
    peer: acp::Peer,
    // The folder goes when the turn is over.
    _scratch: tempfile::TempDir,
    _skill: Option<tempfile::TempDir>,
}

fn engine_error(error: impl std::fmt::Display) -> Error {
    Error::new(Kind::Engine, error.to_string())
}

impl Runner for EngineRunner {
    type Turn = Turn;

    fn is_installed(&self, engine: &Engine) -> bool {
        crate::exec::executable(Path::new(&engine.command)).is_some()
    }

    async fn open(&self, engine: &Engine, skill: Option<PathBuf>) -> Result<Opened<Turn>> {
        let scratch = tempfile::Builder::new()
            .prefix("legos-scratch-")
            .tempdir()
            .map_err(internal)?;
        let cwd = scratch.path();
        let mut peer = acp::Peer::spawn(engine, cwd, true).map_err(engine_error)?;
        peer.initialize(cwd, true).await.map_err(engine_error)?;
        let delivered = skill.is_some() && peer.supports_additional_directories();
        let version: Vec<PathBuf> = skill.filter(|_| delivered).into_iter().collect();
        let lent = super::skill_files::lend(&version).await?;
        let dirs: Vec<PathBuf> = lent.iter().map(|dir| dir.path().into()).collect();
        peer.session(engine, cwd, true, json!([]), &dirs, None)
            .await
            .map_err(engine_error)?;
        Ok(Opened {
            session: peer.native_id.clone(),
            delivered,
            turn: Turn {
                peer,
                _scratch: scratch,
                _skill: lent,
            },
        })
    }

    async fn ask(&self, mut turn: Turn, prompt: String) -> Answer {
        let input = json!({
            "sessionId": turn.peer.native_id,
            "prompt": [{"type": "text", "text": prompt}],
        });
        let mut collected = String::new();
        let native_id = turn.peer.native_id.clone();
        let reply = tokio::time::timeout(
            Duration::from_secs(900),
            turn.peer.call("session/prompt", input, |frame| {
                let method = frame["method"].as_str().unwrap_or_default().to_owned();
                let params = frame["params"].clone();
                let session_matches = params["sessionId"] == native_id;
                if method == "session/update"
                    && session_matches
                    && params["update"]["sessionUpdate"] == "agent_message_chunk"
                {
                    collected.push_str(
                        params["update"]["content"]["text"]
                            .as_str()
                            .unwrap_or_default(),
                    );
                }
                async move {
                    if method == "session/request_permission" {
                        return Ok(acp::IncomingReply::Result(acp::reject(&params)));
                    }
                    Ok(acp::IncomingReply::None)
                }
            }),
        )
        .await;
        let result: std::result::Result<Value, String> = match reply {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => Err(error.to_string()),
            Err(_) => Err("Skill test timed out".to_owned()),
        };
        let ok = result.as_ref().ok();
        Answer {
            stop_reason: ok.and_then(|v| v["stopReason"].as_str()).map(Into::into),
            usage: ok
                .map(|v| &v["usage"])
                .filter(|usage| !usage.is_null())
                .cloned(),
            text: collected,
            failed: result.err(),
        }
    }
}
