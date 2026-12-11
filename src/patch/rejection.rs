//! Why an edit was refused, and the object the contract's §4 returns for it.

use serde_json::{Map, Value, json};

use crate::decode;
use crate::tree::Item;

pub const UNKNOWN_ITEM: &str = "WARP-E0501";
/// An edit's `expect` is not the digest the item has now.
pub const EXPECTATION_MISMATCH: &str = "WARP-E0502";
/// The template each code carries ([diagnostics.md] §3).
pub const TEMPLATES: &[(&str, &str)] = &[
    (UNKNOWN_ITEM, "unknown-item"),
    (EXPECTATION_MISMATCH, "expectation-mismatch"),
    (decode::NOT_REPLACEABLE, "not-replaceable"),
    (decode::MALFORMED, "malformed-subtree"),
    ("WARP-E0505", "name-in-use"),
    ("WARP-E0506", "module-has-no-tree"),
];

/// The responses already given, by `request_id` (§3, idempotence).
#[derive(Debug, Default)]

pub(super) struct Rejection {
    code: &'static str,
    params: Vec<(&'static str, Value)>,
    item: Option<String>,
    current: Option<Value>,
}

impl Rejection {
    pub(super) fn new(code: &'static str, item: Option<String>) -> Self {
        Self {
            code,
            params: Vec::new(),
            item,
            current: None,
        }
    }

    pub(super) fn param(mut self, name: &'static str, value: impl Into<Value>) -> Self {
        self.params.push((name, value.into()));
        self
    }

    pub(super) fn current(mut self, item: Option<&Item>) -> Self {
        self.current = item.map(|item| {
            serde_json::from_str(&crate::canonical::item(item))
                .expect("canonical bytes are a JSON value")
        });
        self
    }

    /// The object the contract's §4 returns for this edit.
    pub(super) fn json(&self, edit: usize) -> Value {
        let template = TEMPLATES
            .iter()
            .find(|(code, _)| *code == self.code)
            .map(|(_, template)| *template)
            .unwrap_or("malformed-subtree");

        let params: Map<String, Value> = self
            .params
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect();

        let mut object = json!({
            "edit": edit,
            "code": self.code,
            "message": { "template": template, "params": params },
        });

        if let Some(item) = &self.item {
            object["item"] = Value::String(item.clone());
        }
        object["current"] = self.current.clone().unwrap_or(Value::Null);
        object
    }
}
