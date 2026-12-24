//! What an engine asks, read from its protocol.

use application::chat::Question;
use domain::chat::{ChatInfo, Choice, Rule, Tool};
use domain::engines::Engine;
use serde_json::{Value, json};

use super::field;
use crate::engines::acp;
use crate::security::token_hash;

pub(super) fn choices(options: &Value) -> Vec<Choice> {
    options
        .as_array()
        .into_iter()
        .flatten()
        .map(|option| Choice {
            id: field(option, "optionId").into(),
            kind: field(option, "kind").into(),
        })
        .collect()
}

pub fn question(params: &Value, chat: &ChatInfo, agent: &str, engine: &Engine) -> Question {
    let call = &params["toolCall"];
    let raw = &call["rawInput"];
    let tool = Tool {
        kind: field(call, "kind").into(),
        title: field(call, "title").into(),
        command: field(raw, "command").into(),
        server: call["server"]
            .as_str()
            .or_else(|| call["_meta"]["server"].as_str())
            .map(Into::into),
        reaches_out: raw.as_object().is_some_and(|raw| {
            [
                "command",
                "cmd",
                "argv",
                "script",
                "path",
                "file_path",
                "url",
            ]
            .iter()
            .any(|key| raw.contains_key(*key))
        }),
    };
    // The same words as ever, or a remembered command would be asked again.
    let fingerprint = token_hash(
        &json!([
            agent,
            chat.space_id,
            chat.source_id,
            acp::probe_key(engine),
            raw
        ])
        .to_string(),
    );
    let rule = raw["command"].as_str().map(|command| Rule {
        fingerprint,
        agent_id: agent.into(),
        space_id: chat.space_id.clone(),
        source_id: chat.source_id.clone(),
        engine_id: engine.id(),
        pattern: command.trim().into(),
    });
    Question {
        choices: choices(&params["options"]),
        tool_call: call.to_string(),
        options: params["options"].to_string(),
        tool,
        rule,
    }
}

#[cfg(test)]
mod tests {
    use domain::chat::ChatKind;

    use super::*;

    #[test]
    fn an_input_that_names_a_command_a_path_or_an_address_reaches_out() {
        let chat = ChatInfo {
            kind: ChatKind::Session,
            id: "ses_1".into(),
            agent_id: String::new(),
            space_id: "spc_1".into(),
            source_id: None,
            goal_id: String::new(),
            access: None,
            read_only: false,
        };
        let engine = Engine {
            key: "x".into(),
            name: "X".into(),
            command: "x".into(),
            args: vec![],
            read_only: None,
            custom: true,
        };
        let reaches_out = |key: &str| {
            let params = json!({"toolCall": {"rawInput": {key: "v"}}});
            question(&params, &chat, "agt_1", &engine).tool.reaches_out
        };
        for key in [
            "command",
            "cmd",
            "argv",
            "script",
            "path",
            "file_path",
            "url",
        ] {
            assert!(reaches_out(key), "{key}");
        }
        assert!(!reaches_out("title"));
    }
}
