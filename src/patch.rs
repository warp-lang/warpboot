//! A patch: the edits of [contract §4], all of them or none of them.
//!
//! An edit names an item by ID and may carry `expect`, the digest the item had
//! when the client computed the edit. Every edit is applied to the state the
//! package is in — the contract's §3 rebasing — and one refusal refuses the
//! patch: nothing is written, no record is registered, and the revision is the
//! one the request carried. The codes are the `5xxx` class of [diagnostics.md]
//! §3, and a delete is checked against the state the patch produces, so deleting
//! a caller and its callee together is one change ([decision 0010]).
//!
//! The response object is not built here. §4 describes it in prose — the new
//! revision, each edit's digest, and one rejection per edit — and gives no
//! object, so [`Outcome`] names those three and leaves their wire form to the
//! decision filed for it ([warp#133]).
//!
//! [contract §4]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [decision 0010]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0010-a-rename-and-a-deletion-are-edits-of-their-own.md
//! [warp#133]: https://github.com/warp-lang/warp/issues/133

mod delete;
mod rename;
mod replace;
mod session;
mod state;

pub use session::Session;

use std::fmt;
use std::io;
use std::path::Path;

use serde_json::{Map, Value};

use crate::decode::Part;
use state::State;

/// A patch edits an ID no item in the package has.
pub const UNKNOWN_ITEM: &str = "WARP-E0501";
/// An edit's `expect` is not the digest the target item has now.
pub const EXPECTATION_MISMATCH: &str = "WARP-E0502";
/// A part the item's kind does not have, or an `append` to one.
pub const NOT_REPLACEABLE: &str = "WARP-E0503";
/// A node that is not the shape its part has.
pub const MALFORMED_SUBTREE: &str = "WARP-E0504";
/// An item's kind and name are taken in its module by an item that is not retired.
pub const NAME_IN_USE: &str = "WARP-E0505";
/// A `delete` names an item that the produced state still references.
pub const ITEM_STILL_REFERENCED: &str = "WARP-E0507";

/// One request of [§4], read.
///
/// [§4]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The client's name for the patch, which a resend repeats (§3).
    pub request_id: Option<String>,
    /// The revision the client last saw.
    pub revision: String,
    /// The edits, in the order they are applied.
    pub edits: Vec<Edit>,
}

/// One edit of §4.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    /// `{"item", "expect", "replace", "with"}`.
    Replace {
        /// The item edited.
        item: String,
        /// The digest the item should have.
        expect: Option<String>,
        /// The part replaced.
        part: Part,
        /// The canonical node it is replaced with.
        with: Value,
    },
    /// `{"item", "expect", "replace": "examples", "append": [...]}`.
    Append {
        /// The item edited.
        item: String,
        /// The digest the item should have.
        expect: Option<String>,
        /// The examples added to the end of its own.
        with: Value,
    },
    /// `{"item", "expect", "rename"}`.
    Rename {
        /// The item renamed.
        item: String,
        /// The digest the item should have.
        expect: Option<String>,
        /// The name it is given, which its record is rewritten with.
        name: String,
    },
    /// `{"item", "expect", "delete": null}`.
    Delete {
        /// The item deleted.
        item: String,
        /// The digest the item should have.
        expect: Option<String>,
    },
}

/// What a request is not: the object does not describe a patch this compiler can
/// read. Nothing is applied, and nothing is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Malformed(pub String);

impl fmt::Display for Malformed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One refused edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejection {
    /// Which edit of the request was refused, by its position in `edits`.
    pub edit: usize,
    /// The catalogue code the refusal carries.
    pub code: &'static str,
    /// The template whose name the code carries.
    pub template: &'static str,
    /// The item the edit named, or the item a `delete` was refused for.
    pub item: Option<String>,
    /// The item as it is now, as its canonical node, so a client retries without
    /// re-reading.
    pub current: Option<String>,
    /// The items a `delete` is still named by, and where.
    pub related: Vec<Related>,
}

/// Where another item names the item a `delete` was refused for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Related {
    /// The referring item.
    pub item: String,
    /// The first byte of the reference in that item's printed form.
    pub from: usize,
    /// One past its last byte.
    pub to: usize,
}

/// What a patch did, or why it did nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The revision the patch produced, or the one the request carried when an
    /// edit was refused.
    pub revision: String,
    /// The digest each edit produced; a `delete` produces none. Empty when the
    /// patch was refused, because no edit produced a tree.
    pub digests: Vec<Option<String>>,
    /// One entry per refused edit; empty when the patch was applied.
    pub rejections: Vec<Rejection>,
}

impl Outcome {
    /// Whether the patch was applied.
    pub fn applied(&self) -> bool {
        self.rejections.is_empty()
    }
}

/// Reads a §4 request object.
pub fn request(value: &Value) -> Result<Request, Malformed> {
    let object = value
        .as_object()
        .ok_or_else(|| Malformed("a patch is an object".to_owned()))?;
    only(
        object,
        &["op", "contract", "request_id", "revision", "edits"],
        "a patch",
    )?;

    if let Some(op) = object.get("op") {
        if op.as_str() != Some("patch") {
            return Err(Malformed(format!("`{op}` is not the patch operation")));
        }
    }

    let revision = object
        .get("revision")
        .and_then(Value::as_str)
        .ok_or_else(|| Malformed("a patch carries the `revision` the client saw".to_owned()))?
        .to_owned();
    let request_id = match object.get("request_id") {
        Some(id) => Some(
            id.as_str()
                .ok_or_else(|| Malformed("`request_id` is a string".to_owned()))?
                .to_owned(),
        ),
        None => None,
    };
    let edits = object
        .get("edits")
        .and_then(Value::as_array)
        .ok_or_else(|| Malformed("a patch carries an `edits` array".to_owned()))?;

    Ok(Request {
        request_id,
        revision,
        edits: edits.iter().map(edit).collect::<Result<_, _>>()?,
    })
}

fn edit(value: &Value) -> Result<Edit, Malformed> {
    let object = value
        .as_object()
        .ok_or_else(|| Malformed("an edit is an object".to_owned()))?;

    if object.contains_key("new") {
        return Err(Malformed(
            "a `new` edit is not implemented: its `in` names a module by an ID no \
             document defines (warp#140)"
                .to_owned(),
        ));
    }

    only(
        object,
        &[
            "item", "expect", "replace", "with", "append", "rename", "delete",
        ],
        "an edit",
    )?;

    let item = string(object, "item")?;
    let expect = match object.get("expect") {
        Some(value) => Some(
            value
                .as_str()
                .ok_or_else(|| Malformed("`expect` is a digest, which is a string".to_owned()))?
                .to_owned(),
        ),
        None => None,
    };

    let operands: Vec<&str> = ["with", "append", "rename", "delete"]
        .into_iter()
        .filter(|key| object.contains_key(*key))
        .collect();

    match operands.as_slice() {
        ["with"] => {
            let part = Part::named(&string(object, "replace")?)
                .ok_or_else(|| Malformed("`replace` names a part an item has".to_owned()))?;
            Ok(Edit::Replace {
                item,
                expect,
                part,
                with: object["with"].clone(),
            })
        }
        ["append"] => {
            if Part::named(&string(object, "replace")?) != Some(Part::Examples) {
                return Err(Malformed(
                    "`append` adds to `examples` and to nothing else".to_owned(),
                ));
            }
            Ok(Edit::Append {
                item,
                expect,
                with: object["append"].clone(),
            })
        }
        ["rename"] => Ok(Edit::Rename {
            item,
            expect,
            name: string(object, "rename")?,
        }),
        ["delete"] => {
            if !object["delete"].is_null() {
                return Err(Malformed("`delete` carries `null`".to_owned()));
            }
            Ok(Edit::Delete { item, expect })
        }
        _ => Err(Malformed(
            "an edit carries one of `with`, `append`, `rename`, or `delete`".to_owned(),
        )),
    }
}

fn string(object: &Map<String, Value>, key: &str) -> Result<String, Malformed> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Malformed(format!("an edit's `{key}` is a string")))
}

fn only(object: &Map<String, Value>, allowed: &[&str], what: &str) -> Result<(), Malformed> {
    match object.keys().find(|key| !allowed.contains(&key.as_str())) {
        Some(key) => Err(Malformed(format!("{what} has no `{key}`"))),
        None => Ok(()),
    }
}

/// Applies `request` to the package at `root`, all of it or none of it.
pub fn apply(root: &Path, request: &Request) -> io::Result<Outcome> {
    let original = State::read(root)?;
    let mut produced = original.clone();

    let mut digests = Vec::new();
    let mut rejections = Vec::new();
    for (index, edit) in request.edits.iter().enumerate() {
        match produced.edit(index, edit, &original) {
            Ok(digest) => digests.push(digest),
            Err(rejection) => {
                rejections.push(rejection);
                digests.push(None);
            }
        }
    }

    if rejections.is_empty() {
        rejections = produced.unreferenced(&original);
    }

    if !rejections.is_empty() {
        return Ok(Outcome {
            revision: request.revision.clone(),
            digests: Vec::new(),
            rejections,
        });
    }

    let revision = produced.revision();
    produced.write(root)?;
    Ok(Outcome {
        revision,
        digests,
        rejections,
    })
}
