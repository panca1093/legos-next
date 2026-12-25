//! What an engine may read and write through Studio.

use serde_json::json;

use crate::acp::{Engine, IncomingReply, Peer};

fn sh_engine(script: &str) -> Engine {
    Engine {
        key: "sh_test".into(),
        name: "ShTest".into(),
        command: "/bin/sh".into(),
        args: vec!["-c".into(), script.into()],
        read_only: None,
        custom: true,
    }
}

#[tokio::test]
async fn peer_sends_real_jsonrpc_error_for_denied_fs_requests() {
    crate::store::in_app(async || {
            let tmp = tempfile::tempdir().unwrap();
            let script = r#"read req
printf '{"jsonrpc":"2.0","id":"fs1","method":"fs/read_text_file","params":{"path":"/etc/passwd"}}\n'
read reply1
printf '{"jsonrpc":"2.0","id":"fs2","method":"fs/write_text_file","params":{"path":"out.txt","content":"hi"}}\n'
read reply2
printf '{"jsonrpc":"2.0","id":"1","result":{"r1":%s,"r2":%s}}\n' "$reply1" "$reply2"
"#;
            let mut peer = Peer::spawn(&sh_engine(script), tmp.path(), true).unwrap();
            let cwd = tmp.path().to_path_buf();
            let res = peer
                .call("session/prompt", json!({}), move |frame| {
                    let cwd = cwd.clone();
                    async move {
                        let method = frame["method"].as_str().unwrap_or("");
                        if matches!(method, "fs/read_text_file" | "fs/write_text_file") {
                            return Ok(
                                match crate::turn::file_request(&cwd, method, &frame["params"], true)
                                    .await
                                {
                                    Ok(v) => IncomingReply::Result(v),
                                    Err(e) => IncomingReply::Error {
                                        code: -32000,
                                        message: e.to_string(),
                                    },
                                },
                            );
                        }
                        Ok(IncomingReply::None)
                    }
                })
                .await
                .unwrap();

            assert_eq!(res["r1"]["error"]["code"], -32000, "r1: {res}");
            assert!(
                res["r1"]["error"]["message"]
                    .as_str()
                    .unwrap_or("")
                    .contains("path outside workspace"),
                "r1: {res}"
            );
            assert_eq!(res["r2"]["error"]["code"], -32000, "r2: {res}");
            assert!(
                res["r2"]["error"]["message"]
                    .as_str()
                    .unwrap_or("")
                    .contains("write not allowed"),
                "r2: {res}"
            );
        })
        .await;
}
