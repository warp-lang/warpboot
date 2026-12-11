//! `patch`: the contract's edit operation ([toolchain-api.md] §4).
//!
//! A patch names items by ID and replaces a named part of each, all or nothing:
//! a request in which any edit is refused changes no tree, and the revision it
//! answers with is the one it was given. Every edit may carry an `expect` — the
//! digest the item had when the edit was computed — so a change that landed in
//! between is a refusal rather than an edit applied three lines off (§3).
//!
//! Two things this module does not do yet, each its own change: writing the
//! printed tree back to the package, and the record registration an accepted
//! patch performs ([identity.md] §4). Until they land, `patch` answers with the
//! revision a state *would* have.
//!
//! [toolchain-api.md]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md
use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

use crate::contract;
use crate::identity::Registry;
use crate::package::Package;

mod edit;
mod rejection;
mod state;

#[cfg(test)]
mod tests;

use edit::apply_edit;
pub use rejection::{EXPECTATION_MISMATCH, TEMPLATES, UNKNOWN_ITEM};
use state::State;

#[derive(Debug, Default)]
pub struct Seen {
    responses: BTreeMap<String, Value>,
}

impl Seen {
    /// A session that has answered nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many requests this session has answered.
    pub fn len(&self) -> usize {
        self.responses.len()
    }

    /// Whether the session has answered nothing yet.
    pub fn is_empty(&self) -> bool {
        self.responses.is_empty()
    }
}

/// Answers one `patch` request against the package at `root`.
///
/// `Err` is a request the toolchain cannot read at all — no `request_id`, no
/// `edits` — which the transport turns into a protocol error rather than a
/// rejection, because there is no edit to attach it to.
pub fn apply(root: &Path, request: &Value, seen: &mut Seen) -> Result<Value, String> {
    let request_id = request
        .get("request_id")
        .and_then(Value::as_str)
        .ok_or("the request has no `request_id`")?
        .to_owned();

    if let Some(response) = seen.responses.get(&request_id) {
        return Ok(response.clone());
    }

    let edits = request
        .get("edits")
        .and_then(Value::as_array)
        .ok_or("the request has no `edits`")?
        .clone();

    let package = Package::read(root).map_err(|error| error.to_string())?;
    let registry = Registry::read(root).map_err(|error| error.to_string())?;

    let before = State::of(&package);
    let mut after = before.clone();
    let mut produced = Vec::new();
    let mut rejections = Vec::new();

    for (index, edit) in edits.iter().enumerate() {
        match apply_edit(&mut after, &registry, edit, &before) {
            Ok((item, digest)) => {
                produced.push(json!({ "edit": index, "item": item, "digest": digest }))
            }
            Err(rejection) => rejections.push(rejection.json(index)),
        }
    }

    let response = if rejections.is_empty() {
        json!({
            "contract": contract::CONTRACT,
            "request_id": request_id,
            "revision": after.revision(),
            "edits": produced,
        })
    } else {
        json!({
            "contract": contract::CONTRACT,
            "request_id": request_id,
            "revision": before.revision(),
            "edits": [],
            "rejected": rejections,
        })
    };

    seen.responses.insert(request_id, response.clone());
    Ok(response)
}
