//! Applying one edit: a part replaced, or an item added.

use serde_json::{Map, Value};

use crate::decode::{self, Failure, Part};
use crate::identity::{self, Registry};

use super::rejection::{EXPECTATION_MISMATCH, Rejection, UNKNOWN_ITEM};
use super::state::State;

pub(super) fn apply_edit(
    state: &mut State,
    registry: &Registry,
    edit: &Value,
    before: &State,
) -> Result<(String, String), Rejection> {
    let Some(object) = edit.as_object() else {
        return Err(
            Rejection::new(decode::MALFORMED, None).param("because", "an edit is an object")
        );
    };

    if object.contains_key("new") {
        return add(state, registry, object);
    }

    let id = object
        .get("item")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            Rejection::new(UNKNOWN_ITEM, None).param("because", "the edit names no `item`")
        })?
        .to_owned();

    let Some((at, index)) = state.find(&id) else {
        return Err(Rejection::new(UNKNOWN_ITEM, Some(id.clone())).param("item", id));
    };

    let current = before
        .find(&id)
        .map(|(at, index)| &before.modules[at].items[index]);
    let item = state.modules[at].items[index].clone();

    if let Some(expected) = object.get("expect").and_then(Value::as_str) {
        let found = identity::item_digest(&item);
        if expected != found {
            return Err(Rejection::new(EXPECTATION_MISMATCH, Some(id.clone()))
                .param("expected", expected.to_owned())
                .param("found", found)
                .current(current));
        }
    }

    let Some(part) = object.get("replace").and_then(Value::as_str) else {
        return Err(Rejection::new(decode::MALFORMED, Some(id.clone()))
            .param("because", "the edit replaces nothing")
            .current(current));
    };

    let Some(part) = Part::named(part) else {
        return Err(Rejection::new(decode::MALFORMED, Some(id.clone()))
            .param("because", format!("`{part}` is not a part of an item"))
            .current(current));
    };

    let replaced = if let Some(append) = object.get("append") {
        if part != Part::Examples {
            return Err(Rejection::new(decode::NOT_REPLACEABLE, Some(id.clone()))
                .param("part", part.name())
                .current(current));
        }
        decode::append(&item, append)
    } else {
        let Some(with) = object.get("with") else {
            return Err(Rejection::new(decode::MALFORMED, Some(id.clone()))
                .param("because", "the edit has neither `with` nor `append`")
                .current(current));
        };
        decode::replace(&item, part, with)
    };

    let replaced = replaced.map_err(|failure: Failure| {
        Rejection::new(failure.code, Some(id.clone()))
            .param("because", failure.message)
            .current(current)
    })?;

    let digest = identity::item_digest(&replaced);
    state.modules[at].items[index] = replaced;
    Ok((id, digest))
}

/// A `new` edit: an item added to a module.
pub(super) fn add(
    state: &mut State,
    registry: &Registry,
    edit: &Map<String, Value>,
) -> Result<(String, String), Rejection> {
    let module_name = edit
        .get("in")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            Rejection::new(UNKNOWN_ITEM, None).param("because", "the new item names no module")
        })?
        .to_owned();

    let Some(at) = state.module(&module_name) else {
        return Err(Rejection::new(UNKNOWN_ITEM, None)
            .param("module", module_name.clone())
            .param("because", "no module has that path"));
    };

    let new = edit.get("new").ok_or_else(|| {
        Rejection::new(decode::MALFORMED, None).param("because", "`new` carries no item")
    })?;

    let item = decode::item(new)
        .map_err(|failure| Rejection::new(failure.code, None).param("because", failure.message))?;

    let kind = identity::Kind::of(&item);
    let name = item.name();
    if state.modules[at]
        .items
        .iter()
        .any(|known| identity::Kind::of(known) == kind && known.name() == name)
    {
        return Err(Rejection::new("WARP-E0505", None)
            .param("module", module_name)
            .param("name", name.to_owned()));
    }

    let mut items = state.modules[at].items.clone();
    items.push(item.clone());
    let records = registry.records(&state.modules[at].path, &items);
    let id = records.last().map(|record| record.id()).unwrap_or_default();

    let digest = identity::item_digest(&item);
    state.modules[at].items.push(item);
    state.modules[at].ids.push(id.clone());
    Ok((id, digest))
}
