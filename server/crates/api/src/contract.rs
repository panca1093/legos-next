//! For tests: what `openapi.yaml` lists for an answer.

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::json;

/// The names of the first `properties:` after these places in the contract, read by indentation.
pub fn listed(places: &[&str]) -> BTreeSet<String> {
    let mut text = include_str!("../../../../api/openapi.yaml");
    for place in places.iter().chain(&["properties:\n"]) {
        text = text.split_once(place).expect(place).1;
    }
    let depth = |line: &str| line.len() - line.trim_start().len();
    let own = text.lines().next().map(depth).expect("a property");
    text.lines()
        .take_while(|line| depth(line) >= own)
        .filter(|line| depth(line) == own)
        .map(|line| line.trim().split(':').next().unwrap().to_owned())
        .collect()
}

pub fn keys(answer: impl Serialize) -> BTreeSet<String> {
    json!(answer).as_object().unwrap().keys().cloned().collect()
}
