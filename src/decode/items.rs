//! §2: items — the reader for each item kind, what a signature and a body
//! replace per kind, an `example` block, and the doc and example lists a
//! replacement writes back.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use serde_json::Value;

use super::expressions::expr;
use super::statements::block;
use super::types::{effect, field, param, ty, type_param, variant};
use super::{Failure, Node, Res};
use crate::tree::{
    Const, ErrorItem, Example, Fn as Function, Instruction, Item, Primitive, Skill, TypeItem,
};

pub(super) fn examples_of(item: &Item) -> Vec<Example> {
    match item {
        Item::Fn(item) => item.examples.clone(),
        Item::Type(item) => item.examples.clone(),
        Item::Error(item) => item.examples.clone(),
        Item::Const(item) => item.examples.clone(),
        Item::Primitive(item) => item.examples.clone(),
        Item::Instruction(_) | Item::Skill(_) => Vec::new(),
    }
}

pub(super) fn with_examples(item: &Item, examples: Vec<Example>) -> Item {
    let mut item = item.clone();
    match &mut item {
        Item::Fn(item) => item.examples = examples,
        Item::Type(item) => item.examples = examples,
        Item::Error(item) => item.examples = examples,
        Item::Const(item) => item.examples = examples,
        Item::Primitive(item) => item.examples = examples,
        Item::Instruction(_) | Item::Skill(_) => {}
    }
    item
}

pub(super) fn with_docs(item: &Item, docs: Vec<String>) -> Item {
    let mut item = item.clone();
    match &mut item {
        Item::Fn(item) => item.doc = docs,
        Item::Type(item) => item.doc = docs,
        Item::Error(item) => item.doc = docs,
        Item::Const(item) => item.doc = docs,
        Item::Primitive(item) => item.doc = docs,
        Item::Instruction(_) | Item::Skill(_) => {}
    }
    item
}

/// The signature keys an item's kind has ([decision 0007]).
///
/// [decision 0007]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0007-a-patch-carries-canonical-subtrees.md
pub(super) fn signature(item: &Item, value: &Value, at: &str) -> Res<Item> {
    let mut node = Node::of(value, at)?;
    let mut item = item.clone();

    match &mut item {
        Item::Fn(current) => {
            current.public = node.public()?;
            current.name = node.string("name")?;
            current.type_params = node.list("type_params", type_param)?;
            current.params = node.list("params", param)?;
            current.returns = node.node("returns", ty)?;
            current.effects = node.list("effects", effect)?;
            current.requires = node.optional("requires", expr)?;
            current.ensures = node.optional("ensures", expr)?;
        }
        Item::Primitive(current) => {
            current.public = node.public()?;
            current.name = node.string("name")?;
            current.type_params = node.list("type_params", type_param)?;
            current.params = node.list("params", param)?;
            current.returns = node.node("returns", ty)?;
            current.effects = node.list("effects", effect)?;
        }
        Item::Const(current) => {
            current.public = node.public()?;
            current.name = node.string("name")?;
            current.ty = node.node("ty", ty)?;
        }
        Item::Type(current) => {
            current.public = node.public()?;
            current.name = node.string("name")?;
            current.type_params = node.list("type_params", type_param)?;
        }
        Item::Error(current) => {
            current.public = node.public()?;
            current.name = node.string("name")?;
        }
        Item::Instruction(current) => {
            current.name = node.string("name")?;
            current.items = node.strings("for")?;
        }
        Item::Skill(current) => {
            current.name = node.string("name")?;
            current.items = node.strings("for")?;
        }
    }

    node.finish()?;
    Ok(item)
}

/// The node that holds an item's body, per kind ([decision 0007]).
///
/// [decision 0007]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0007-a-patch-carries-canonical-subtrees.md
pub(super) fn body(item: &Item, value: &Value, at: &str) -> Res<Item> {
    let mut item = item.clone();

    match &mut item {
        Item::Fn(current) => {
            current.body = block(value, at)?;
        }
        Item::Const(current) => {
            current.value = expr(value, at)?;
        }
        Item::Type(current) => {
            let mut node = Node::of(value, at)?;
            current.fields = node.list("fields", field)?;
            current.variants = node.list("variants", variant)?;
            node.finish()?;
        }
        Item::Error(current) => {
            let mut node = Node::of(value, at)?;
            current.fields = node.list("fields", field)?;
            node.finish()?;
        }
        Item::Instruction(current) => {
            let mut node = Node::of(value, at)?;
            current.text = node.string("text")?;
            node.finish()?;
        }
        Item::Skill(current) => {
            let mut node = Node::of(value, at)?;
            current.text = node.string("text")?;
            node.finish()?;
        }
        Item::Primitive(_) => return Err(Failure::not_replaceable("primitive", "body")),
    }

    Ok(item)
}

pub(super) fn function(node: &mut Node<'_>) -> Res<Function> {
    Ok(Function {
        public: node.public()?,
        name: node.string("name")?,
        type_params: node.list("type_params", type_param)?,
        params: node.list("params", param)?,
        returns: node.node("returns", ty)?,
        effects: node.list("effects", effect)?,
        requires: node.optional("requires", expr)?,
        ensures: node.optional("ensures", expr)?,
        body: node.node("body", block)?,
        examples: node.list("examples", example)?,
        doc: node.strings("doc")?,
        remark: node.remark()?,
    })
}

pub(super) fn primitive(node: &mut Node<'_>) -> Res<Primitive> {
    Ok(Primitive {
        public: node.public()?,
        name: node.string("name")?,
        type_params: node.list("type_params", type_param)?,
        params: node.list("params", param)?,
        returns: node.node("returns", ty)?,
        effects: node.list("effects", effect)?,
        examples: node.list("examples", example)?,
        doc: node.strings("doc")?,
        remark: node.remark()?,
    })
}

pub(super) fn type_item(node: &mut Node<'_>) -> Res<TypeItem> {
    Ok(TypeItem {
        public: node.public()?,
        name: node.string("name")?,
        type_params: node.list("type_params", type_param)?,
        fields: node.list("fields", field)?,
        variants: node.list("variants", variant)?,
        examples: node.list("examples", example)?,
        doc: node.strings("doc")?,
        remark: node.remark()?,
        close_remark: node.remark_named("close_remark")?,
    })
}

pub(super) fn error_item(node: &mut Node<'_>) -> Res<ErrorItem> {
    Ok(ErrorItem {
        public: node.public()?,
        name: node.string("name")?,
        fields: node.list("fields", field)?,
        examples: node.list("examples", example)?,
        doc: node.strings("doc")?,
        remark: node.remark()?,
        close_remark: node.remark_named("close_remark")?,
    })
}

pub(super) fn constant(node: &mut Node<'_>) -> Res<Const> {
    Ok(Const {
        public: node.public()?,
        name: node.string("name")?,
        ty: node.node("ty", ty)?,
        value: node.node("value", expr)?,
        examples: node.list("examples", example)?,
        doc: node.strings("doc")?,
        remark: node.remark()?,
    })
}

pub(super) fn instruction(node: &mut Node<'_>) -> Res<Instruction> {
    Ok(Instruction {
        name: node.string("name")?,
        items: node.strings("for")?,
        text: node.string("text")?,
        remark: node.remark()?,
        close_remark: node.remark_named("close_remark")?,
    })
}

pub(super) fn skill(node: &mut Node<'_>) -> Res<Skill> {
    Ok(Skill {
        name: node.string("name")?,
        items: node.strings("for")?,
        text: node.string("text")?,
        remark: node.remark()?,
        close_remark: node.remark_named("close_remark")?,
    })
}

pub(super) fn example(value: &Value, at: &str) -> Res<Example> {
    let mut node = Node::of(value, at)?;
    let example = Example {
        name: node.string("name")?,
        body: node.node("body", block)?,
        remark: node.remark()?,
        close_remark: node.remark_named("close_remark")?,
    };
    node.finish()?;
    Ok(example)
}
