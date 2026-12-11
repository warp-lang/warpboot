//! The inverse of the canonical writer: a node on the wire becomes a tree node.
//!
//! [Decision 0007] fixes what a patch's `with` and `append` carry: a canonical
//! node of [grammar.md] §7 — the object the writer in `canonical` produces, read
//! back. One encoding serves both directions, so the bytes a client sends are
//! the bytes whose hash is the digest its edit must `expect`.
//!
//! Decoding is strict on purpose: a key the node does not have, a key it must
//! have and does not, or a value of the wrong kind is `WARP-E0504
//! malformed-subtree`, never a silently dropped field. Contract §10 lets a
//! client ignore what it does not know in a *response*; a request goes the other
//! way, and a node applied with its unknown parts dropped is a patch nobody
//! wrote.
//!
//! One file per region of §7's node shapes, mirroring the parser: [items] is
//! §2, [types] §3, [statements] §4, [expressions] §5 with the [strings] it
//! carries, [patterns] §6 and the [literals] they match. What every region
//! shares is here: the object being read, the failure a strict read produces,
//! the item-level parts a patch names, and the entry points a caller uses.
//!
//! [Decision 0007]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0007-a-patch-carries-canonical-subtrees.md
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use std::collections::BTreeSet;
use std::fmt::Display;

use serde_json::{Map, Value};

use crate::tree::{Expr, Float, Item};
use expressions::expr;
use items::{
    body, constant, error_item, example, examples_of, function, instruction, primitive, signature,
    skill, type_item, with_docs, with_examples,
};

mod expressions;
mod items;
mod literals;
mod patterns;
mod statements;
mod strings;
mod types;

#[cfg(test)]
mod tests;

/// A node that is not the shape its part has ([diagnostics.md] §3).
pub const MALFORMED: &str = "WARP-E0504";

/// A part replaced on a kind that does not have it.
pub const NOT_REPLACEABLE: &str = "WARP-E0503";

/// Why a node could not become a tree node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The code a rejection carries.
    pub code: &'static str,
    /// Where the node went wrong, and how, for a person to read.
    pub message: String,
}

impl Failure {
    /// A node that is not the shape its part has.
    pub fn malformed(at: &str, why: impl Display) -> Self {
        Self {
            code: MALFORMED,
            message: format!("{at}: {why}"),
        }
    }

    /// A part the item's kind does not have.
    pub fn not_replaceable(kind: &str, part: &str) -> Self {
        Self {
            code: NOT_REPLACEABLE,
            message: format!("a `{kind}` has no `{part}` to replace"),
        }
    }
}

/// What a caller gets back: a tree node, or the reason there is none.
pub type Res<T> = Result<T, Failure>;

/// One part of an item that `replace` may name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// `item`: the whole thing.
    Item,
    /// `signature`: the interface keys for the kind.
    Signature,
    /// `body`: the node that holds the body.
    Body,
    /// `docs`: the doc text, one string per line.
    Docs,
    /// `examples`: the example blocks.
    Examples,
}

impl Part {
    /// The part `name` is, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "item" => Some(Part::Item),
            "signature" => Some(Part::Signature),
            "body" => Some(Part::Body),
            "docs" => Some(Part::Docs),
            "examples" => Some(Part::Examples),
            _ => None,
        }
    }

    /// The name the contract uses.
    pub fn name(self) -> &'static str {
        match self {
            Part::Item => "item",
            Part::Signature => "signature",
            Part::Body => "body",
            Part::Docs => "docs",
            Part::Examples => "examples",
        }
    }
}

/// The item `value` describes, or why there is none.
pub fn item(value: &Value) -> Res<Item> {
    let mut node = Node::of(value, "item")?;
    let kind = node.kind()?;

    let item = match kind.as_str() {
        "fn" => function(&mut node).map(Item::Fn),
        "type" => type_item(&mut node).map(Item::Type),
        "error" => error_item(&mut node).map(Item::Error),
        "const" => constant(&mut node).map(Item::Const),
        "primitive" => primitive(&mut node).map(Item::Primitive),
        "instruction" => instruction(&mut node).map(Item::Instruction),
        "skill" => skill(&mut node).map(Item::Skill),
        other => Err(Failure::malformed(
            &node.path("kind"),
            format!("`{other}` is not an item kind"),
        )),
    }?;

    node.finish()?;
    Ok(item)
}

/// `item` with one part of it replaced by the node in `value`.
pub fn replace(item: &Item, part: Part, value: &Value) -> Res<Item> {
    let at = format!("item.{}", part.name());

    match part {
        Part::Item => self::item(value),
        Part::Signature => signature(item, value, &at),
        Part::Body => body(item, value, &at),
        Part::Docs => array_of(value, &at, text).map(|docs| with_docs(item, docs)),
        Part::Examples => {
            array_of(value, &at, example).map(|examples| with_examples(item, examples))
        }
    }
    .map_err(|failure| match failure.code {
        NOT_REPLACEABLE => failure,
        _ => Failure {
            code: failure.code,
            message: format!("{}: {}", kind_name(item), failure.message),
        },
    })
}

/// `item` with the examples in `value` added to the end of its own.
pub fn append(item: &Item, value: &Value) -> Res<Item> {
    let added = array_of(value, "edit.append", example)?;

    if matches!(item, Item::Instruction(_) | Item::Skill(_)) {
        return Err(Failure::not_replaceable(kind_name(item), "examples"));
    }

    let mut examples = examples_of(item);
    examples.extend(added);
    Ok(with_examples(item, examples))
}

/// The kind name an item's canonical form carries.
pub fn kind_name(item: &Item) -> &'static str {
    match item {
        Item::Fn(_) => "fn",
        Item::Type(_) => "type",
        Item::Error(_) => "error",
        Item::Const(_) => "const",
        Item::Primitive(_) => "primitive",
        Item::Instruction(_) => "instruction",
        Item::Skill(_) => "skill",
    }
}

/// One node being read, with the keys already taken.
struct Node<'a> {
    map: &'a Map<String, Value>,
    at: String,
    taken: BTreeSet<&'static str>,
}

impl<'a> Node<'a> {
    fn of(value: &'a Value, at: &str) -> Res<Self> {
        match value.as_object() {
            Some(map) => Ok(Self {
                map,
                at: at.to_owned(),
                taken: BTreeSet::new(),
            }),
            None => Err(Failure::malformed(at, "expected an object")),
        }
    }

    /// Where a key of this node is, for a message.
    fn path(&self, key: &str) -> String {
        format!("{}.{key}", self.at)
    }

    /// Takes a key whether or not it is there.
    fn take(&mut self, key: &'static str) -> Option<&'a Value> {
        self.taken.insert(key);
        self.map.get(key)
    }

    /// Takes `kind`, which every tagged node has.
    fn kind(&mut self) -> Res<String> {
        self.string("kind")
    }

    /// Takes a key, or says it is missing.
    fn required(&mut self, key: &'static str) -> Res<&'a Value> {
        self.take(key)
            .ok_or_else(|| Failure::malformed(&self.at, format!("no `{key}`")))
    }

    /// Takes a string.
    fn string(&mut self, key: &'static str) -> Res<String> {
        let at = self.path(key);
        let value = self.required(key)?;
        text(value, &at)
    }

    /// Takes a key whose value may be `null`.
    fn opt_string(&mut self, key: &'static str) -> Res<Option<String>> {
        let at = self.path(key);
        match self.required(key)? {
            Value::Null => Ok(None),
            value => Ok(Some(text(value, &at)?)),
        }
    }

    /// Takes a remark: `null` when there is none.
    fn remark(&mut self) -> Res<Option<String>> {
        self.opt_string("remark")
    }

    /// Takes a remark under a name other than `remark`.
    fn remark_named(&mut self, key: &'static str) -> Res<Option<String>> {
        self.opt_string(key)
    }

    /// Takes a boolean.
    fn boolean(&mut self, key: &'static str) -> Res<bool> {
        let at = self.path(key);
        self.required(key)?
            .as_bool()
            .ok_or_else(|| Failure::malformed(&at, "expected `true` or `false`"))
    }

    /// Takes `public`, which every item that has one carries.
    fn public(&mut self) -> Res<bool> {
        self.boolean("public")
    }

    /// Takes a non-negative integer, which canonical writes as a number.
    fn integer(&mut self, key: &'static str) -> Res<u128> {
        let at = self.path(key);
        let value = self.required(key)?;
        value
            .to_string()
            .parse()
            .map_err(|_| Failure::malformed(&at, "expected a non-negative integer"))
    }

    /// Takes a float, which canonical writes as a number and `null` for the
    /// values a JSON number cannot hold.
    fn float(&mut self, key: &'static str) -> Res<Float> {
        let at = self.path(key);
        match self.required(key)? {
            Value::Null => Ok(Float(u64::MAX)),
            value => value
                .as_f64()
                .map(Float::of)
                .ok_or_else(|| Failure::malformed(&at, "expected a number")),
        }
    }

    /// Takes an array of strings.
    fn strings(&mut self, key: &'static str) -> Res<Vec<String>> {
        self.list(key, text)
    }

    /// Takes the array a key must hold.
    fn array(&mut self, key: &'static str) -> Res<&'a [Value]> {
        let at = self.path(key);
        match self.required(key)? {
            Value::Array(array) => Ok(array),
            _ => Err(Failure::malformed(&at, "expected an array")),
        }
    }

    /// Takes an array, decoding each element.
    fn list<T>(
        &mut self,
        key: &'static str,
        each: impl Fn(&'a Value, &str) -> Res<T>,
    ) -> Res<Vec<T>> {
        let child = self.path(key);
        let values = self.array(key)?;
        values
            .iter()
            .enumerate()
            .map(|(at, value)| each(value, &format!("{child}[{at}]")))
            .collect()
    }

    /// Takes a key that may hold an array or `null`.
    fn optional_list<T>(
        &mut self,
        key: &'static str,
        each: impl Fn(&'a Value, &str) -> Res<T>,
    ) -> Res<Option<Vec<T>>> {
        let at = self.path(key);
        match self.required(key)? {
            Value::Null => Ok(None),
            Value::Array(array) => array
                .iter()
                .enumerate()
                .map(|(index, value)| each(value, &format!("{at}[{index}]")))
                .collect::<Res<Vec<T>>>()
                .map(Some),
            _ => Err(Failure::malformed(&at, "expected null or an array")),
        }
    }

    /// Takes a key that holds one node.
    fn node<T>(&mut self, key: &'static str, each: impl Fn(&'a Value, &str) -> Res<T>) -> Res<T> {
        let at = self.path(key);
        let value = self.required(key)?;
        each(value, &at)
    }

    /// Takes a key that holds one node or `null`.
    fn optional<T>(
        &mut self,
        key: &'static str,
        each: impl Fn(&'a Value, &str) -> Res<T>,
    ) -> Res<Option<T>> {
        let at = self.path(key);
        match self.required(key)? {
            Value::Null => Ok(None),
            value => each(value, &at).map(Some),
        }
    }

    /// Takes an array of `{name, value}` initializers.
    fn initials(&mut self, key: &'static str) -> Res<Vec<(String, Expr)>> {
        self.list(key, |value, at| {
            let mut node = Node::of(value, at)?;
            let initial = (node.string("name")?, node.node("value", expr)?);
            node.finish()?;
            Ok(initial)
        })
    }

    /// Says which keys the node carried that its shape does not have.
    fn finish(&self) -> Res<()> {
        let unknown: Vec<&str> = self
            .map
            .keys()
            .filter(|key| !self.taken.contains(key.as_str()))
            .map(String::as_str)
            .collect();

        match unknown.first() {
            Some(key) => Err(Failure::malformed(
                &self.at,
                format!("`{key}` is not part of this node"),
            )),
            None => Ok(()),
        }
    }
}

/// An array of nodes, which is what `docs`, `examples`, and `append` carry.
fn array_of<T>(value: &Value, at: &str, each: impl Fn(&Value, &str) -> Res<T>) -> Res<Vec<T>> {
    match value.as_array() {
        Some(items) => items
            .iter()
            .enumerate()
            .map(|(index, value)| each(value, &format!("{at}[{index}]")))
            .collect(),
        None => Err(Failure::malformed(at, "expected an array")),
    }
}

fn text(value: &Value, at: &str) -> Res<String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| Failure::malformed(at, "expected a string"))
}
