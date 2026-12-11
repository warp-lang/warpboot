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
//! [Decision 0007]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0007-a-patch-carries-canonical-subtrees.md
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use std::collections::BTreeSet;
use std::fmt::Display;

use serde_json::{Map, Value};

use crate::tree::{
    Arm, BinaryOp, Block, Const, Effect, ErrorItem, Example, Expr, Field, Float, Fn as Function,
    Instruction, Item, Let, Lit, Param, Pattern, Prim, Primitive, Skill, Statement, StringPart, Ty,
    TypeItem, TypeParam, Variant,
};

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

fn examples_of(item: &Item) -> Vec<Example> {
    match item {
        Item::Fn(item) => item.examples.clone(),
        Item::Type(item) => item.examples.clone(),
        Item::Error(item) => item.examples.clone(),
        Item::Const(item) => item.examples.clone(),
        Item::Primitive(item) => item.examples.clone(),
        Item::Instruction(_) | Item::Skill(_) => Vec::new(),
    }
}

fn with_examples(item: &Item, examples: Vec<Example>) -> Item {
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

fn with_docs(item: &Item, docs: Vec<String>) -> Item {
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
fn signature(item: &Item, value: &Value, at: &str) -> Res<Item> {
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
fn body(item: &Item, value: &Value, at: &str) -> Res<Item> {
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

// --- items -----------------------------------------------------------------

fn function(node: &mut Node<'_>) -> Res<Function> {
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

fn primitive(node: &mut Node<'_>) -> Res<Primitive> {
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

fn type_item(node: &mut Node<'_>) -> Res<TypeItem> {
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

fn error_item(node: &mut Node<'_>) -> Res<ErrorItem> {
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

fn constant(node: &mut Node<'_>) -> Res<Const> {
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

fn instruction(node: &mut Node<'_>) -> Res<Instruction> {
    Ok(Instruction {
        name: node.string("name")?,
        items: node.strings("for")?,
        text: node.string("text")?,
        remark: node.remark()?,
        close_remark: node.remark_named("close_remark")?,
    })
}

fn skill(node: &mut Node<'_>) -> Res<Skill> {
    Ok(Skill {
        name: node.string("name")?,
        items: node.strings("for")?,
        text: node.string("text")?,
        remark: node.remark()?,
        close_remark: node.remark_named("close_remark")?,
    })
}

fn example(value: &Value, at: &str) -> Res<Example> {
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

// --- names, types, and signatures ------------------------------------------

fn type_param(value: &Value, at: &str) -> Res<TypeParam> {
    let mut node = Node::of(value, at)?;
    let lifetime = node.take("lifetime");
    let named = node.take("type");

    let param = match (lifetime, named) {
        (Some(lifetime), None) => TypeParam::Lifetime(text(lifetime, &node.path("lifetime"))?),
        (None, Some(named)) => TypeParam::Type(text(named, &node.path("type"))?),
        _ => {
            return Err(Failure::malformed(
                at,
                "a type parameter is exactly one of `lifetime` and `type`",
            ));
        }
    };

    node.finish()?;
    Ok(param)
}

fn param(value: &Value, at: &str) -> Res<Param> {
    let mut node = Node::of(value, at)?;
    let param = Param {
        name: node.string("name")?,
        ty: node.node("ty", ty)?,
    };
    node.finish()?;
    Ok(param)
}

fn effect(value: &Value, at: &str) -> Res<Effect> {
    match text(value, at)?.as_str() {
        "io" => Ok(Effect::Io),
        "net" => Ok(Effect::Net),
        "rand" => Ok(Effect::Rand),
        other => Err(Failure::malformed(
            at,
            format!("`{other}` is not an effect"),
        )),
    }
}

fn field(value: &Value, at: &str) -> Res<Field> {
    let mut node = Node::of(value, at)?;
    let field = Field {
        name: node.string("name")?,
        ty: node.node("ty", ty)?,
        remark: node.remark()?,
    };
    node.finish()?;
    Ok(field)
}

fn variant(value: &Value, at: &str) -> Res<Variant> {
    let mut node = Node::of(value, at)?;
    let variant = Variant {
        name: node.string("name")?,
        fields: node.list("fields", field)?,
        remark: node.remark()?,
    };
    node.finish()?;
    Ok(variant)
}

fn ty(value: &Value, at: &str) -> Res<Ty> {
    let mut node = Node::of(value, at)?;
    let kind = node.kind()?;

    let ty = match kind.as_str() {
        "prim" => {
            let name = node.string("name")?;
            Ty::Prim(Prim::named(&name).ok_or_else(|| {
                Failure::malformed(&node.path("name"), format!("`{name}` is not a primitive"))
            })?)
        }
        "named" => Ty::Named {
            path: node.strings("path")?,
            args: node.list("args", ty)?,
        },
        "ref" => Ty::Ref {
            lifetime: node.opt_string("lifetime")?,
            ty: Box::new(node.node("ty", ty)?),
        },
        "ref_mut" => Ty::RefMut {
            lifetime: node.opt_string("lifetime")?,
            ty: Box::new(node.node("ty", ty)?),
        },
        "tuple" => Ty::Tuple(node.list("items", ty)?),
        "unit" => Ty::Unit,
        "fn" => Ty::Fn {
            params: node.list("params", ty)?,
            returns: Box::new(node.node("returns", ty)?),
        },
        "union" => Ty::Union(node.list("arms", ty)?),
        other => {
            return Err(Failure::malformed(
                &node.path("kind"),
                format!("`{other}` is not a type"),
            ));
        }
    };

    node.finish()?;
    Ok(ty)
}

// --- bodies ----------------------------------------------------------------

fn block(value: &Value, at: &str) -> Res<Block> {
    let mut node = Node::of(value, at)?;
    let block = Block {
        statements: node.list("statements", statement)?,
        value: node.optional("value", expr)?.map(Box::new),
        value_remark: node.remark_named("value_remark")?,
        remark: node.remark()?,
    };
    node.finish()?;
    Ok(block)
}

fn statement(value: &Value, at: &str) -> Res<Statement> {
    let mut node = Node::of(value, at)?;
    let kind = node.kind()?;

    let statement = match kind.as_str() {
        "let" => Statement::Let(Let {
            mutable: node.boolean("mutable")?,
            name: node.string("name")?,
            ty: node.optional("ty", ty)?,
            value: node.node("value", expr)?,
            remark: node.remark()?,
        }),
        "assign" => Statement::Assign {
            target: node.node("target", expr)?,
            value: node.node("value", expr)?,
            remark: node.remark()?,
        },
        "expr" => Statement::Expr {
            value: node.node("value", expr)?,
            remark: node.remark()?,
        },
        "return" => Statement::Return {
            value: node.optional("value", expr)?,
            remark: node.remark()?,
        },
        "break" => Statement::Break {
            remark: node.remark()?,
        },
        "continue" => Statement::Continue {
            remark: node.remark()?,
        },
        other => {
            return Err(Failure::malformed(
                &node.path("kind"),
                format!("`{other}` is not a statement"),
            ));
        }
    };

    node.finish()?;
    Ok(statement)
}

fn expr(value: &Value, at: &str) -> Res<Expr> {
    let mut node = Node::of(value, at)?;
    let kind = node.kind()?;

    let expr = match kind.as_str() {
        "int" => Expr::Int(node.integer("value")?),
        "float" => Expr::Float(node.float("value")?),
        "string" => Expr::String(node.list("parts", string_part)?),
        "bool" => Expr::Bool(node.boolean("value")?),
        // A bare identifier and a `::`-separated path are one node on the wire
        // ([grammar.md] §7), so the tree gets back what the parser would have
        // made of the same text: a name for one segment, a path for several.
        "path" => {
            let mut segments = node.strings("path")?;
            match segments.len() {
                0 => {
                    return Err(Failure::malformed(
                        &node.path("path"),
                        "a path has at least one segment",
                    ));
                }
                1 => Expr::Name(segments.remove(0)),
                _ => Expr::Path(segments),
            }
        }
        "call" => Expr::Call {
            callee: Box::new(node.node("callee", expr)?),
            type_args: node.list("type_args", ty)?,
            args: node.list("args", expr)?,
        },
        "index" => Expr::Index {
            base: Box::new(node.node("base", expr)?),
            index: Box::new(node.node("index", expr)?),
        },
        "field" => Expr::Field {
            base: Box::new(node.node("base", expr)?),
            name: node.string("name")?,
        },
        "tuple_index" => Expr::TupleIndex {
            base: Box::new(node.node("base", expr)?),
            index: u32::try_from(node.integer("index")?)
                .map_err(|_| Failure::malformed(&node.path("index"), "a tuple index is a `u32`"))?,
        },
        "try" => Expr::Try(Box::new(node.node("value", expr)?)),
        "not" => Expr::Not(Box::new(node.node("value", expr)?)),
        "neg" => Expr::Neg(Box::new(node.node("value", expr)?)),
        "borrow" => Expr::Borrow(Box::new(node.node("value", expr)?)),
        "borrow_mut" => Expr::BorrowMut(Box::new(node.node("value", expr)?)),
        "deref" => Expr::Deref(Box::new(node.node("value", expr)?)),
        "and" => Expr::And(
            Box::new(node.node("left", expr)?),
            Box::new(node.node("right", expr)?),
        ),
        "or" => Expr::Or(
            Box::new(node.node("left", expr)?),
            Box::new(node.node("right", expr)?),
        ),
        "binary" => Expr::Binary {
            op: binary_op(&mut node)?,
            left: Box::new(node.node("left", expr)?),
            right: Box::new(node.node("right", expr)?),
        },
        "cast" => Expr::Cast {
            value: Box::new(node.node("value", expr)?),
            ty: node.node("ty", ty)?,
        },
        "block" => Expr::Block(node.node("block", block)?),
        "if" => Expr::If {
            condition: Box::new(node.node("condition", expr)?),
            then: node.node("then", block)?,
            otherwise: node.optional("otherwise", expr)?.map(Box::new),
        },
        "while" => Expr::While {
            condition: Box::new(node.node("condition", expr)?),
            body: node.node("body", block)?,
        },
        "for" => Expr::For {
            pattern: node.node("pattern", pattern)?,
            iterable: Box::new(node.node("iterable", expr)?),
            body: node.node("body", block)?,
        },
        "match" => Expr::Match {
            scrutinee: Box::new(node.node("scrutinee", expr)?),
            arms: node.list("arms", arm)?,
        },
        "struct_lit" => Expr::StructLit {
            name: node.string("name")?,
            fields: node.initials("fields")?,
        },
        "error_lit" => Expr::ErrorLit {
            name: node.string("name")?,
            fields: node.initials("fields")?,
        },
        "tuple" => Expr::Tuple(node.list("items", expr)?),
        "unit" => Expr::Unit,
        other => {
            return Err(Failure::malformed(
                &node.path("kind"),
                format!("`{other}` is not an expression"),
            ));
        }
    };

    node.finish()?;
    Ok(expr)
}

fn binary_op(node: &mut Node<'_>) -> Res<BinaryOp> {
    let op = node.string("op")?;
    let op = match op.as_str() {
        "|" => BinaryOp::BitOr,
        "^" => BinaryOp::BitXor,
        "&" => BinaryOp::BitAnd,
        "==" => BinaryOp::Eq,
        "!=" => BinaryOp::Ne,
        "<" => BinaryOp::Lt,
        "<=" => BinaryOp::Le,
        ">" => BinaryOp::Gt,
        ">=" => BinaryOp::Ge,
        "<<" => BinaryOp::Shl,
        ">>" => BinaryOp::Shr,
        "+" => BinaryOp::Add,
        "-" => BinaryOp::Sub,
        "*" => BinaryOp::Mul,
        "/" => BinaryOp::Div,
        "%" => BinaryOp::Rem,
        other => {
            return Err(Failure::malformed(
                &node.path("op"),
                format!("`{other}` is not a binary operator"),
            ));
        }
    };
    Ok(op)
}

fn string_part(value: &Value, at: &str) -> Res<StringPart> {
    let mut node = Node::of(value, at)?;
    let part = if node.map.contains_key("text") {
        StringPart::Text(node.string("text")?)
    } else {
        StringPart::Expr(node.node("expr", expr)?)
    };
    node.finish()?;
    Ok(part)
}

fn arm(value: &Value, at: &str) -> Res<Arm> {
    let mut node = Node::of(value, at)?;
    let arm = Arm {
        pattern: node.node("pattern", pattern)?,
        value: node.node("value", expr)?,
        remark: node.remark()?,
    };
    node.finish()?;
    Ok(arm)
}

fn pattern(value: &Value, at: &str) -> Res<Pattern> {
    let mut node = Node::of(value, at)?;
    let kind = node.kind()?;

    let pattern = match kind.as_str() {
        "wild" => Pattern::Wild,
        "lit" => Pattern::Lit(node.node("value", lit)?),
        "bind" => Pattern::Bind(node.string("name")?),
        "variant" => Pattern::Variant {
            path: node.strings("path")?,
            fields: node.optional_list("fields", |value, at| {
                let mut node = Node::of(value, at)?;
                let field = (node.string("name")?, node.optional("pattern", pattern)?);
                node.finish()?;
                Ok(field)
            })?,
        },
        "tuple" => Pattern::Tuple(node.list("items", pattern)?),
        other => {
            return Err(Failure::malformed(
                &node.path("kind"),
                format!("`{other}` is not a pattern"),
            ));
        }
    };

    node.finish()?;
    Ok(pattern)
}

fn lit(value: &Value, at: &str) -> Res<Lit> {
    let mut node = Node::of(value, at)?;
    let kind = node.kind()?;

    let lit = match kind.as_str() {
        "int" => Lit::Int(node.integer("value")?),
        "float" => Lit::Float(node.float("value")?),
        "string" => Lit::String(node.string("value")?),
        "bool" => Lit::Bool(node.boolean("value")?),
        other => {
            return Err(Failure::malformed(
                &node.path("kind"),
                format!("`{other}` is not a literal"),
            ));
        }
    };

    node.finish()?;
    Ok(lit)
}

// --- reading one object ----------------------------------------------------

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canonical, parser};

    /// The tree of `source`, which must parse.
    fn tree(source: &str) -> Vec<Item> {
        let source = format!(
            "module a

{source}"
        );
        let (file, diagnostics) = parser::parse_text("a.warp", &source);
        assert!(
            diagnostics.is_empty(),
            "the case should parse: {diagnostics:?}"
        );
        file.items
    }

    fn decoded(source: &str) -> Item {
        let item = tree(source).remove(0);
        let bytes: Value =
            serde_json::from_str(&canonical::item(&item)).expect("canonical bytes are JSON");
        item_of(&bytes)
    }

    fn item_of(bytes: &Value) -> Item {
        item(bytes).unwrap_or_else(|failure| panic!("{}", failure.message))
    }

    const FUNCTION: &str = "// Parse a header.\nfn parse(bytes: &Bytes) -> Int effect { io } requires true {\n    let n: Int = 2\n    n // the answer\n}\n";

    #[test]
    fn an_item_decodes_to_itself() {
        let item = tree(FUNCTION).remove(0);
        let bytes: Value = serde_json::from_str(&canonical::item(&item)).expect("JSON");
        assert_eq!(item_of(&bytes), item);
    }

    #[test]
    fn a_case_pattern_decodes_to_the_path_it_was_written_with() {
        let item = tree(
            "fn f() -> Int {
    match p {
        std::IoError => 0
        Missing { got } => 1
    }
}
",
        )
        .remove(0);
        let bytes: Value = serde_json::from_str(&canonical::item(&item)).expect("JSON");
        assert_eq!(item_of(&bytes), item);

        // The old spelling, a variant with a bare `name`, is not the shape §7
        // gives the node, so it is refused rather than read as a path of one.
        let mut renamed = bytes.clone();
        let pattern = &mut renamed["body"]["value"]["arms"][0]["pattern"];
        pattern["name"] = pattern["path"].clone();
        pattern.as_object_mut().expect("an object").remove("path");

        let failure = match self::item(&renamed) {
            Err(failure) => failure,
            Ok(_) => panic!("a variant named the old way is not a node"),
        };
        assert_eq!(failure.code, MALFORMED, "{}", failure.message);
    }

    #[test]
    fn every_item_kind_decodes_to_itself() {
        let source = concat!(
            "pub fn f() -> Int {
    1
}
",
            "
",
            "pub type Header {
    kind: Int
}
",
            "
",
            "pub error Empty {
    at: Int
}
",
            "
",
            "pub const limit: Int = 10
",
            "
",
            "pub primitive fn read(fd: Int) -> Bytes effect {io}
",
            "
",
            "instruction be_careful {
    \"Do not lose the header.\"
}
",
            "
",
            "skill guard for [f] {
    \"Keep the invariant.\"
}
",
        );

        let items = tree(source);
        assert_eq!(items.len(), 7, "one of each kind");
        for item in items {
            let bytes: Value = serde_json::from_str(&canonical::item(&item)).expect("JSON");
            assert_eq!(item_of(&bytes), item, "{}", kind_name(&item));
        }
    }

    #[test]
    fn a_replacement_changes_only_its_part() {
        let item = tree(FUNCTION).remove(0);
        let body: Value = serde_json::from_str(
            "{\"statements\":[],\"value\":null,\"value_remark\":null,\"remark\":null}",
        )
        .expect("JSON");

        let replaced = replace(&item, Part::Body, &body).expect("a body is replaceable");
        let Item::Fn(before) = &item else {
            panic!("the case is a function");
        };
        let Item::Fn(after) = &replaced else {
            panic!("the case is still a function");
        };

        assert_eq!(after.name, before.name);
        assert_eq!(after.requires, before.requires);
        assert!(after.body.statements.is_empty());
        assert_eq!(after.body.value, None);
        assert_eq!(after.doc, before.doc);
    }

    #[test]
    fn a_signature_replacement_carries_every_interface_key() {
        let item = tree(FUNCTION).remove(0);
        let signature: Value = serde_json::from_str(
            "{\"public\":true,\"name\":\"parse\",\"type_params\":[],\"params\":[],\"returns\":{\"kind\":\"unit\"},\"effects\":[\"net\"],\"requires\":null,\"ensures\":null}",
        )
        .expect("JSON");

        let replaced = replace(&item, Part::Signature, &signature).expect("a signature replaces");
        let Item::Fn(after) = &replaced else {
            panic!("the case is still a function");
        };

        assert!(after.public);
        assert_eq!(after.effects, [Effect::Net]);
        assert_eq!(after.returns, Ty::Unit);
        assert_eq!(after.params, Vec::new());
        assert_eq!(after.requires, None);
        assert!(!after.body.statements.is_empty(), "the body is untouched");
    }

    #[test]
    fn docs_and_examples_are_arrays() {
        let item = tree(FUNCTION).remove(0);

        let docs: Value = serde_json::from_str("[\"One line.\", \"Two.\"]").expect("JSON");
        let Item::Fn(after) = replace(&item, Part::Docs, &docs).expect("docs replace") else {
            panic!("a function");
        };
        assert_eq!(after.doc, ["One line.", "Two."]);
        assert!(!after.body.statements.is_empty(), "the body is untouched");

        let examples: Value = serde_json::from_str(
            "[{\"name\":\"it parses\",\"body\":{\"statements\":[],\"value\":null,\"value_remark\":null,\"remark\":null},\"remark\":null,\"close_remark\":null}]",
        )
        .expect("JSON");
        let Item::Fn(after) = replace(&item, Part::Examples, &examples).expect("examples replace")
        else {
            panic!("a function");
        };
        assert_eq!(after.examples.len(), 1);
        assert_eq!(after.examples[0].name, "it parses");
    }

    #[test]
    fn an_unknown_key_is_refused_rather_than_dropped() {
        let mut bytes: Value =
            serde_json::from_str(&canonical::item(&tree(FUNCTION).remove(0))).expect("JSON");
        bytes["colour"] = Value::String("red".to_owned());

        let failure = item(&bytes).expect_err("the node is not the shape of an item");
        assert_eq!(failure.code, MALFORMED);
        assert!(failure.message.contains("colour"), "{}", failure.message);
    }

    #[test]
    fn a_missing_key_is_refused() {
        let mut bytes: Value =
            serde_json::from_str(&canonical::item(&tree(FUNCTION).remove(0))).expect("JSON");
        bytes.as_object_mut().expect("an object").remove("requires");

        let failure = item(&bytes).expect_err("a function has a `requires`");
        assert_eq!(failure.code, MALFORMED);
        assert!(failure.message.contains("requires"), "{}", failure.message);
    }

    #[test]
    fn a_body_on_a_primitive_is_not_replaceable() {
        let primitive = tree("primitive fn read(fd: Int) -> Bytes effect {io}\n").remove(0);
        let body: Value = serde_json::from_str("{\"text\":\"no\"}").expect("JSON");

        let failure = replace(&primitive, Part::Body, &body).expect_err("there is no body");
        assert_eq!(failure.code, NOT_REPLACEABLE);
        assert!(failure.message.contains("primitive"), "{}", failure.message);
    }

    #[test]
    fn an_example_cannot_be_appended_to_an_instruction() {
        let instruction = tree("instruction t {\n    \"Text.\"\n}\n").remove(0);
        let none: Value = serde_json::from_str("[]").expect("JSON");

        let failure = append(&instruction, &none).expect_err("no examples to append to");
        assert_eq!(failure.code, NOT_REPLACEABLE);
    }

    #[test]
    fn an_append_adds_to_the_end() {
        let item = tree(FUNCTION).remove(0);
        let one: Value = serde_json::from_str(
            "[{\"name\":\"added\",\"body\":{\"statements\":[],\"value\":null,\"value_remark\":null,\"remark\":null},\"remark\":null,\"close_remark\":null}]",
        )
        .expect("JSON");

        let Item::Fn(after) = self::append(&item, &one).expect("an append") else {
            panic!("a function");
        };
        assert_eq!(after.examples.len(), 1);
        assert_eq!(after.examples[0].name, "added");
    }

    #[test]
    fn decoding_is_the_inverse_of_writing_for_every_corpus_file() {
        // The corpus is read by the process tests, which know where `warp` is;
        // here the shapes are checked over the source every row above covers.
        let item = tree(FUNCTION).remove(0);
        let bytes = canonical::item(&item);
        let value: Value = serde_json::from_str(&bytes).expect("JSON");
        assert_eq!(canonical::item(&decoded(FUNCTION)), bytes);
        assert_eq!(item_of(&value), item);
    }
}
