//! The canonical tree ([grammar.md] §7).
//!
//! One node per production, and nothing else: the tree holds no source text, no
//! spans, and no formatting. A span is recomputed from the printed form, which
//! is why nothing here carries one ([contract §6]).
//!
//! Items are the tree's unit and are what a client names by ID; an `example` is
//! a part of the item it follows rather than an item of its own (§7). Every node
//! that prints a line owns the remark at the end of it ([decision 0006]), so a
//! program's comments are part of what it is rather than a list beside it.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
//! [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [decision 0006]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0006-a-remark-belongs-to-the-node-it-ends.md

/// A file: its `module` declaration and its items, in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// The module path the file declares, segment by segment.
    pub module: Vec<String>,
    /// The items, in source order.
    pub items: Vec<Item>,
}

/// One item of a file.
///
/// The variants differ a great deal in size — a function carries a body and an
/// item does not — and boxing them would hide the shapes §7 is about, so the
/// tree keeps them inline: it is built once per file and never collected.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// A function with a body.
    Fn(Fn),
    /// A struct or an enum.
    Type(TypeItem),
    /// An error case.
    Error(ErrorItem),
    /// A constant.
    Const(Const),
    /// A function declared without a body.
    Primitive(Primitive),
    /// Prose about the module.
    Instruction(Instruction),
    /// Prose about named items.
    Skill(Skill),
}

impl Item {
    /// The name the item is written with.
    pub fn name(&self) -> &str {
        match self {
            Item::Fn(item) => &item.name,
            Item::Type(item) => &item.name,
            Item::Error(item) => &item.name,
            Item::Const(item) => &item.name,
            Item::Primitive(item) => &item.name,
            Item::Instruction(item) => &item.name,
            Item::Skill(item) => &item.name,
        }
    }

    /// The `example` blocks bound to the item, in source order.
    pub fn examples(&self) -> &[Example] {
        match self {
            Item::Fn(item) => &item.examples,
            Item::Type(item) => &item.examples,
            Item::Error(item) => &item.examples,
            Item::Const(item) => &item.examples,
            Item::Primitive(item) => &item.examples,
            Item::Instruction(_) => &[],
            Item::Skill(_) => &[],
        }
    }

    /// The `example` blocks bound to the item, as they can be extended.
    pub fn examples_mut(&mut self) -> Option<&mut Vec<Example>> {
        match self {
            Item::Fn(item) => Some(&mut item.examples),
            Item::Type(item) => Some(&mut item.examples),
            Item::Error(item) => Some(&mut item.examples),
            Item::Const(item) => Some(&mut item.examples),
            Item::Primitive(item) => Some(&mut item.examples),
            Item::Instruction(_) | Item::Skill(_) => None,
        }
    }

    /// Gives the item a new name, which a `rename` edit does (contract §4).
    pub fn set_name(&mut self, name: &str) {
        match self {
            Item::Fn(item) => item.name = name.to_owned(),
            Item::Type(item) => item.name = name.to_owned(),
            Item::Error(item) => item.name = name.to_owned(),
            Item::Const(item) => item.name = name.to_owned(),
            Item::Primitive(item) => item.name = name.to_owned(),
            Item::Instruction(item) => item.name = name.to_owned(),
            Item::Skill(item) => item.name = name.to_owned(),
        }
    }

    /// The doc text above the item, one line per `//`.
    pub fn doc(&self) -> &[String] {
        match self {
            Item::Fn(item) => &item.doc,
            Item::Type(item) => &item.doc,
            Item::Error(item) => &item.doc,
            Item::Const(item) => &item.doc,
            Item::Primitive(item) => &item.doc,
            Item::Instruction(_) | Item::Skill(_) => &[],
        }
    }
}

/// A function: everything a reader can see without reading the body, then the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fn {
    /// Whether the item is `pub`.
    pub public: bool,
    /// The name.
    pub name: String,
    /// Type and lifetime parameters, in the order written.
    pub type_params: Vec<TypeParam>,
    /// The parameters.
    pub params: Vec<Param>,
    /// The return type, which may be a union carrying error cases.
    pub returns: Ty,
    /// The effects declared, empty when the clause is absent.
    pub effects: Vec<Effect>,
    /// The precondition, if any.
    pub requires: Option<Expr>,
    /// The postcondition, if any.
    pub ensures: Option<Expr>,
    /// The body.
    pub body: Block,
    /// The `example` blocks bound to this item.
    pub examples: Vec<Example>,
    /// The doc text above the item, one line per `//`.
    pub doc: Vec<String>,
    /// The remark at the end of the item's first line.
    pub remark: Option<String>,
}

/// A function declared without a body: the runtime's, not the repository's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Primitive {
    /// Whether the item is `pub`.
    pub public: bool,
    /// The name.
    pub name: String,
    /// Type and lifetime parameters.
    pub type_params: Vec<TypeParam>,
    /// The parameters.
    pub params: Vec<Param>,
    /// The return type.
    pub returns: Ty,
    /// The effects declared.
    pub effects: Vec<Effect>,
    /// The `example` blocks bound to this item.
    pub examples: Vec<Example>,
    /// The doc text above the item.
    pub doc: Vec<String>,
    /// The remark at the end of the item's line.
    pub remark: Option<String>,
}

/// A struct or an enum: exactly one of `fields` and `variants` is populated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeItem {
    /// Whether the item is `pub`.
    pub public: bool,
    /// The name.
    pub name: String,
    /// Type and lifetime parameters.
    pub type_params: Vec<TypeParam>,
    /// The fields, when the body is a field list.
    pub fields: Vec<Field>,
    /// The variants, when the body is a variant list.
    pub variants: Vec<Variant>,
    /// The `example` blocks bound to this item.
    pub examples: Vec<Example>,
    /// The doc text above the item.
    pub doc: Vec<String>,
    /// The remark at the end of the item's first line.
    pub remark: Option<String>,
    /// The remark at the end of the line its closing brace sits on.
    pub close_remark: Option<String>,
}

/// One enum variant, with the fields it carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    /// The variant's name.
    pub name: String,
    /// The fields it carries.
    pub fields: Vec<Field>,
    /// The remark at the end of the line the variant starts on.
    pub remark: Option<String>,
}

/// One named field of a struct, a variant, or an error case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// The field's name.
    pub name: String,
    /// The field's type.
    pub ty: Ty,
    /// The remark at the end of the field's line.
    pub remark: Option<String>,
}

/// An error case: a type a function may return.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorItem {
    /// Whether the item is `pub`.
    pub public: bool,
    /// The name.
    pub name: String,
    /// The fields the error carries.
    pub fields: Vec<Field>,
    /// The `example` blocks bound to this item.
    pub examples: Vec<Example>,
    /// The doc text above the item.
    pub doc: Vec<String>,
    /// The remark at the end of the item's first line.
    pub remark: Option<String>,
    /// The remark at the end of the line its closing brace sits on.
    pub close_remark: Option<String>,
}

/// A constant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Const {
    /// Whether the item is `pub`.
    pub public: bool,
    /// The name.
    pub name: String,
    /// The declared type.
    pub ty: Ty,
    /// The value.
    pub value: Expr,
    /// The `example` blocks bound to this item.
    pub examples: Vec<Example>,
    /// The doc text above the item.
    pub doc: Vec<String>,
    /// The remark at the end of the item's line.
    pub remark: Option<String>,
}

/// An `example` block: evidence for the item it follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Example {
    /// The name its string gives it.
    pub name: String,
    /// What it runs.
    pub body: Block,
    /// The remark at the end of the example's first line.
    pub remark: Option<String>,
    /// The remark at the end of the line its closing brace sits on.
    pub close_remark: Option<String>,
}

/// Prose about a module, and optionally about items in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instruction {
    /// The name.
    pub name: String,
    /// The items it governs, by name; empty for the whole module.
    pub items: Vec<String>,
    /// The prose.
    pub text: String,
    /// The remark at the end of the item's first line.
    pub remark: Option<String>,
    /// The remark at the end of the line its closing brace sits on.
    pub close_remark: Option<String>,
}

/// Prose about named items: a procedure, where an `instruction` is a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    /// The name.
    pub name: String,
    /// The items it governs, by name.
    pub items: Vec<String>,
    /// The prose.
    pub text: String,
    /// The remark at the end of the item's first line.
    pub remark: Option<String>,
    /// The remark at the end of the line its closing brace sits on.
    pub close_remark: Option<String>,
}

/// A type or lifetime parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeParam {
    /// A lifetime, written `'a`.
    Lifetime(String),
    /// A type, written `T`.
    Type(String),
}

/// One parameter of a signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    /// The name.
    pub name: String,
    /// The type.
    pub ty: Ty,
}

/// An effect a function may perform ([model.md] §9).
///
/// [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// `io`.
    Io,
    /// `net`.
    Net,
    /// `rand`.
    Rand,
}

/// A block: statements, then an optional value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// The statements, in source order.
    pub statements: Vec<Statement>,
    /// The trailing expression, which is the block's value.
    pub value: Option<Box<Expr>>,
    /// The remark at the end of the line the value sits on.
    pub value_remark: Option<String>,
    /// The remark at the end of the line its closing brace sits on.
    pub remark: Option<String>,
}

/// One statement of a block. A newline ends it (R3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Statement {
    /// `let` a binding.
    Let(Let),
    /// Assign to a place.
    Assign {
        /// The place.
        target: Expr,
        /// What it becomes.
        value: Expr,
        /// The remark at the end of the statement's line.
        remark: Option<String>,
    },
    /// An expression whose value is discarded.
    Expr {
        /// The expression.
        value: Expr,
        /// The remark at the end of the statement's line.
        remark: Option<String>,
    },
    /// `return`, with an optional value.
    Return {
        /// The value returned, if any.
        value: Option<Expr>,
        /// The remark at the end of the statement's line.
        remark: Option<String>,
    },
    /// `break`.
    Break {
        /// The remark at the end of the statement's line.
        remark: Option<String>,
    },
    /// `continue`.
    Continue {
        /// The remark at the end of the statement's line.
        remark: Option<String>,
    },
}

/// A `let` binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Let {
    /// Whether the binding is `mut`.
    pub mutable: bool,
    /// The name.
    pub name: String,
    /// The type, when the source gives one.
    pub ty: Option<Ty>,
    /// The value.
    pub value: Expr,
    /// The remark at the end of the binding's line.
    pub remark: Option<String>,
}

/// An expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    /// An integer literal, already read from its base.
    Int(u128),
    /// A float literal.
    Float(Float),
    /// A string literal: literal text and interpolated expressions.
    String(Vec<StringPart>),
    /// `true` or `false`.
    Bool(bool),
    /// A single-segment name.
    Name(String),
    /// A multi-segment path.
    Path(Vec<String>),
    /// A call, with optional generic arguments.
    Call {
        /// What is called.
        callee: Box<Expr>,
        /// The generic arguments, when written `::<…>`.
        type_args: Vec<Ty>,
        /// The arguments.
        args: Vec<Expr>,
    },
    /// `a[i]`.
    Index {
        /// The place indexed.
        base: Box<Expr>,
        /// The index.
        index: Box<Expr>,
    },
    /// `a.name`.
    Field {
        /// The value whose field is read.
        base: Box<Expr>,
        /// The field's name.
        name: String,
    },
    /// `a.0`.
    TupleIndex {
        /// The value whose element is read.
        base: Box<Expr>,
        /// The position.
        index: u32,
    },
    /// `try expr`.
    Try(Box<Expr>),
    /// `!a`.
    Not(Box<Expr>),
    /// `-a`.
    Neg(Box<Expr>),
    /// `&a`.
    Borrow(Box<Expr>),
    /// `&mut a`.
    BorrowMut(Box<Expr>),
    /// `*a`.
    Deref(Box<Expr>),
    /// `a && b`.
    And(Box<Expr>, Box<Expr>),
    /// `a || b`.
    Or(Box<Expr>, Box<Expr>),
    /// A binary operator other than `&&` and `||`.
    Binary {
        /// The operator, as written.
        op: BinaryOp,
        /// The left operand.
        left: Box<Expr>,
        /// The right operand.
        right: Box<Expr>,
    },
    /// `a as T`.
    Cast {
        /// The value cast.
        value: Box<Expr>,
        /// The target type.
        ty: Ty,
    },
    /// A block used as an expression.
    Block(Block),
    /// `if` with an optional `else`.
    If {
        /// The condition.
        condition: Box<Expr>,
        /// What runs when it holds.
        then: Block,
        /// What runs otherwise.
        otherwise: Option<Box<Expr>>,
    },
    /// `while`.
    While {
        /// The condition.
        condition: Box<Expr>,
        /// The body.
        body: Block,
    },
    /// `for` over a collection.
    For {
        /// What each element binds to.
        pattern: Pattern,
        /// The collection.
        iterable: Box<Expr>,
        /// The body.
        body: Block,
    },
    /// `match`.
    Match {
        /// What is matched.
        scrutinee: Box<Expr>,
        /// The arms, in source order.
        arms: Vec<Arm>,
    },
    /// A struct literal.
    StructLit {
        /// The type's name.
        name: String,
        /// The fields, in source order.
        fields: Vec<(String, Expr)>,
    },
    /// An `error` literal.
    ErrorLit {
        /// The error case's name.
        name: String,
        /// The fields, in source order.
        fields: Vec<(String, Expr)>,
    },
    /// A tuple, which needs at least two elements or a trailing comma.
    Tuple(Vec<Expr>),
    /// `()`.
    Unit,
}

/// The binary operators the tree distinguishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    /// `|`.
    BitOr,
    /// `^`.
    BitXor,
    /// `&`.
    BitAnd,
    /// `==`.
    Eq,
    /// `!=`.
    Ne,
    /// `<`.
    Lt,
    /// `<=`.
    Le,
    /// `>`.
    Gt,
    /// `>=`.
    Ge,
    /// `<<`.
    Shl,
    /// `>>`.
    Shr,
    /// `+`.
    Add,
    /// `-`.
    Sub,
    /// `*`.
    Mul,
    /// `/`.
    Div,
    /// `%`.
    Rem,
}

/// A float literal, as the bits that read back as the same value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Float(pub u64);

impl Float {
    /// The value.
    pub fn value(self) -> f64 {
        f64::from_bits(self.0)
    }

    /// A value as the literal that prints it.
    pub fn of(value: f64) -> Self {
        Self(value.to_bits())
    }
}

/// One part of a string literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StringPart {
    /// Text as written, with escapes resolved.
    Text(String),
    /// An interpolated expression.
    Expr(Expr),
}

/// A `match` arm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arm {
    /// What the arm matches.
    pub pattern: Pattern,
    /// What it evaluates to.
    pub value: Expr,
    /// The remark at the end of the arm's last line.
    pub remark: Option<String>,
}

/// A pattern (§6): a lower-case name binds, an upper-case one names a variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pattern {
    /// `_`.
    Wild,
    /// A literal.
    Lit(Lit),
    /// A binding, which is a lower-case name.
    Bind(String),
    /// A case, with its fields when it carries them.
    Variant {
        /// The path that names it: one segment, or the module path that declares it.
        path: Vec<String>,
        /// The fields, or `None` when the pattern names none.
        fields: Option<Vec<(String, Option<Pattern>)>>,
    },
    /// A tuple of patterns.
    Tuple(Vec<Pattern>),
}

/// A literal a pattern can match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lit {
    /// An integer.
    Int(u128),
    /// A float.
    Float(Float),
    /// A string, with no interpolation: a pattern matches text, not a computation.
    String(String),
    /// `true` or `false`.
    Bool(bool),
}

/// A type (§3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ty {
    /// `Bool`, `Int`, `U32`, `F64`, `String`, or `Bytes`.
    Prim(Prim),
    /// A named type, with its path and generic arguments.
    Named {
        /// The path, segment by segment.
        path: Vec<String>,
        /// The generic arguments, empty when none are written.
        args: Vec<Ty>,
    },
    /// `&T` or `&'a T`.
    Ref {
        /// The lifetime, when written.
        lifetime: Option<String>,
        /// The referent.
        ty: Box<Ty>,
    },
    /// `&mut T` or `&'a mut T`.
    RefMut {
        /// The lifetime, when written.
        lifetime: Option<String>,
        /// The referent.
        ty: Box<Ty>,
    },
    /// A tuple, which needs at least two elements or a trailing comma.
    Tuple(Vec<Ty>),
    /// `()`.
    Unit,
    /// `fn(A, B) -> T`.
    Fn {
        /// The parameter types.
        params: Vec<Ty>,
        /// The return type.
        returns: Box<Ty>,
    },
    /// `A | B`.
    Union(Vec<Ty>),
}

/// The six primitive types ([types.md] §1).
///
/// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prim {
    /// `Bool`.
    Bool,
    /// `Int`.
    Int,
    /// `U32`.
    U32,
    /// `F64`.
    F64,
    /// `String`.
    String,
    /// `Bytes`.
    Bytes,
}

impl Prim {
    /// The primitive `name` is, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "Bool" => Some(Prim::Bool),
            "Int" => Some(Prim::Int),
            "U32" => Some(Prim::U32),
            "F64" => Some(Prim::F64),
            "String" => Some(Prim::String),
            "Bytes" => Some(Prim::Bytes),
            _ => None,
        }
    }

    /// The name the type is written with.
    pub fn name(self) -> &'static str {
        match self {
            Prim::Bool => "Bool",
            Prim::Int => "Int",
            Prim::U32 => "U32",
            Prim::F64 => "F64",
            Prim::String => "String",
            Prim::Bytes => "Bytes",
        }
    }
}
