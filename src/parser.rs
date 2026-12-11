//! The parser: tokens into the canonical tree ([grammar.md] §2–§6).
//!
//! The tree it builds has no spans and no text ([tree.rs]); every diagnostic it
//! reports is about the file's bytes, because the printer that recomputes an
//! item-relative span arrives in milestone 4 and a span is never guessed.
//!
//! Recovery is per item and per statement: a failure is reported, the rest of
//! the construct is skipped, and the walk continues, so one mistake in a file
//! does not erase every later finding.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use crate::diagnostic::Diagnostic;
use crate::lexer::{self, Kind, Token};
use crate::tree::{
    Arm, BinaryOp, Block, Const, Effect, ErrorItem, Example, Expr, Field, File, Float, Fn,
    Instruction, Item, Let, Lit, Param, Pattern, Prim, Primitive, Skill, Statement, StringPart, Ty,
    TypeItem, TypeParam, Variant,
};

/// Parses `source`, which is what a client holding text needs (contract §4's
/// `parse` operation): the tree, and every place the conversion was not exact.
pub fn parse_text(file: &str, source: &str) -> (File, Vec<Diagnostic>) {
    let (tokens, lexical) = lexer::lex(file, source);
    let (tree, parsed) = parse(file, source, &tokens);
    let mut diagnostics = lexical;
    if diagnostics.is_empty() {
        diagnostics = parsed;
    }
    (tree, diagnostics)
}

/// Parses a file from the tokens the lexer produced for `source`.
pub fn parse(file: &str, source: &str, tokens: &[Token]) -> (File, Vec<Diagnostic>) {
    let mut parser = Parser {
        file,
        source,
        tokens,
        at: 0,
        diagnostics: Vec::new(),
    };
    let tree = parser.file();
    (tree, parser.diagnostics)
}

struct Parser<'a> {
    file: &'a str,
    source: &'a str,
    tokens: &'a [Token<'a>],
    at: usize,
    diagnostics: Vec<Diagnostic>,
}

/// What an item starts with, when what follows a doc run is an item.
const ITEM_KEYWORDS: &[&str] = &[
    "fn",
    "type",
    "error",
    "const",
    "primitive",
    "instruction",
    "skill",
    "example",
];

impl<'a> Parser<'a> {
    // --- the file -----------------------------------------------------------

    fn file(&mut self) -> File {
        let mut module = Vec::new();

        self.skip_newlines();
        if self.at_keyword("module") {
            self.bump();
            module = self.path();
        } else {
            self.report("WARP-E0016", "missing-module-declaration", 0, 0, Vec::new());
        }

        let mut items: Vec<Item> = Vec::new();
        loop {
            self.skip_newlines();
            let doc = self.doc_text();
            self.skip_trivia();
            if self.at_eof() {
                break;
            }

            if self.at_keyword("example") {
                let owner = items
                    .last_mut()
                    .is_some_and(|item| item.examples_mut().is_some());
                if !owner {
                    self.orphan_example();
                    self.recover();
                    continue;
                }

                let Some(example) = self.example() else {
                    self.recover();
                    continue;
                };
                if let Some(item) = items.last_mut() {
                    if let Some(list) = item.examples_mut() {
                        list.push(example);
                    }
                }
                continue;
            }

            match self.item(&doc) {
                Some(item) => items.push(item),
                None => self.recover(),
            }
        }

        File { module, items }
    }

    /// One item, given the doc text that precedes it.
    fn item(&mut self, doc: &[String]) -> Option<Item> {
        let public = self.eat_keyword("pub");

        let item = if self.at_keyword("fn") {
            Item::Fn(self.function(public, doc)?)
        } else if self.at_keyword("primitive") {
            Item::Primitive(self.primitive(public, doc)?)
        } else if self.at_keyword("type") {
            Item::Type(self.type_item(public, doc)?)
        } else if self.at_keyword("error") {
            Item::Error(self.error_item(public, doc)?)
        } else if self.at_keyword("const") {
            Item::Const(self.const_item(public, doc)?)
        } else if self.at_keyword("instruction") {
            Item::Instruction(self.instruction()?)
        } else if self.at_keyword("skill") {
            Item::Skill(self.skill()?)
        } else if self.at_keyword("example") {
            self.orphan_example()?
        } else {
            self.unexpected(&["an item: `fn`, `type`, `error`, `const`, `primitive`, `instruction`, `skill` or `example`"]);
            return None;
        };

        Some(item)
    }

    // --- items --------------------------------------------------------------

    fn function(&mut self, public: bool, doc: &[String]) -> Option<Fn> {
        let start = self.expect_keyword("fn")?.from;
        let name = self.name()?;
        let type_params = self.type_params();
        let params = self.params()?;
        self.expect_punct("->", "`->` and a return type")?;
        let returns = self.ty();

        let effects = self.effect_clause();
        let requires = self.clause("requires");
        let ensures = self.clause("ensures");

        if !self.at_punct("{") {
            let end = self.previous_end().max(start);
            self.report("WARP-E0008", "missing-body", start, end, Vec::new());
            return None;
        }

        let (body, remark) = self.block()?;
        Some(Fn {
            public,
            name,
            type_params,
            params,
            returns,
            effects,
            requires,
            ensures,
            body,
            examples: Vec::new(),
            doc: doc.to_vec(),
            remark,
        })
    }

    fn primitive(&mut self, public: bool, doc: &[String]) -> Option<Primitive> {
        self.expect_keyword("primitive")?;
        self.expect_keyword("fn")?;
        let name = self.name()?;
        let type_params = self.type_params();
        let params = self.params()?;
        self.expect_punct("->", "`->` and a return type")?;
        let returns = self.ty();
        let effects = self.effect_clause();
        let remark = self.line_remark();

        Some(Primitive {
            public,
            name,
            type_params,
            params,
            returns,
            effects,
            examples: Vec::new(),
            doc: doc.to_vec(),
            remark,
        })
    }

    fn type_item(&mut self, public: bool, doc: &[String]) -> Option<TypeItem> {
        self.expect_keyword("type")?;
        let name = self.type_name()?;
        let type_params = self.type_params();
        self.expect_punct("{", "`{` and a type body")?;
        let remark = self.line_remark();

        let mut fields = Vec::new();
        let mut variants = Vec::new();
        let mut close_remark = None;
        let open = self.previous().from;

        loop {
            self.skip_trivia();
            if self.at_punct("}") {
                self.bump();
                close_remark = self.line_remark();
                break;
            }
            if self.at_eof() {
                self.unclosed("{", open);
                break;
            }

            if self.at_type_ident() {
                let name = self.type_name()?;
                let variant_remark = self.line_remark();
                let fields = if self.at_punct("{") {
                    let saved = self.at;
                    self.bump();
                    let parsed = self.fields("}");
                    match parsed {
                        Some(fields) => Some(fields),
                        None => {
                            self.at = saved;
                            None
                        }
                    }
                } else {
                    None
                };
                variants.push(Variant {
                    name,
                    fields: fields.unwrap_or_default(),
                    remark: variant_remark,
                });
            } else {
                let name = self.name()?;
                self.expect_punct(":", "`:` and a field type")?;
                let ty = self.ty();
                let remark = self.line_remark();
                fields.push(Field { name, ty, remark });
            }
        }

        if !fields.is_empty() && !variants.is_empty() {
            let end = self.previous_end();
            self.report("WARP-E0005", "mixed-type-body", open, end, Vec::new());
        }

        Some(TypeItem {
            public,
            name,
            type_params,
            fields,
            variants,
            examples: Vec::new(),
            doc: doc.to_vec(),
            remark,
            close_remark,
        })
    }

    fn error_item(&mut self, public: bool, doc: &[String]) -> Option<ErrorItem> {
        self.expect_keyword("error")?;
        let name = self.type_name()?;

        let (fields, close_remark, remark) = if self.at_punct("{") {
            self.bump();
            let remark = self.line_remark();
            let fields = self.fields("}").unwrap_or_default();
            let close_remark = self.line_remark();
            (fields, close_remark, remark)
        } else {
            (Vec::new(), None, self.line_remark())
        };

        Some(ErrorItem {
            public,
            name,
            fields,
            examples: Vec::new(),
            doc: doc.to_vec(),
            remark,
            close_remark,
        })
    }

    fn const_item(&mut self, public: bool, doc: &[String]) -> Option<Const> {
        self.expect_keyword("const")?;
        let name = self.name()?;
        self.expect_punct(":", "`:` and the constant's type")?;
        let ty = self.ty();
        self.expect_punct("=", "`=` and the constant's value")?;
        let value = self.expression();
        let remark = self.line_remark();

        Some(Const {
            public,
            name,
            ty,
            value,
            examples: Vec::new(),
            doc: doc.to_vec(),
            remark,
        })
    }

    fn instruction(&mut self) -> Option<Instruction> {
        self.expect_keyword("instruction")?;
        let name = self.name()?;
        let items = self.governed_items();
        let remark = self.line_remark();
        let text = self.prose()?;
        let close_remark = self.line_remark();

        Some(Instruction {
            name,
            items,
            text,
            remark,
            close_remark,
        })
    }

    fn skill(&mut self) -> Option<Skill> {
        self.expect_keyword("skill")?;
        let name = self.name()?;
        if !self.at_keyword("for") {
            self.unexpected(&["`for` and the items the skill governs"]);
            self.recover();
            return None;
        }
        let items = self.governed_items();
        let remark = self.line_remark();
        let text = self.prose()?;
        let close_remark = self.line_remark();

        Some(Skill {
            name,
            items,
            text,
            remark,
            close_remark,
        })
    }

    /// `for [a, b]`, or nothing when the item governs its whole module.
    fn governed_items(&mut self) -> Vec<String> {
        let mut items = Vec::new();
        if !self.eat_keyword("for") {
            return items;
        }
        if self.expect_punct("[", "`[` and the items named").is_none() {
            return items;
        }
        loop {
            self.skip_trivia();
            if self.at_punct("]") {
                self.bump();
                break;
            }
            match self.name() {
                Some(name) => items.push(name),
                None => {
                    self.recover_to("]");
                    break;
                }
            }
            self.skip_trivia();
            if self.eat_punct(",") {
                continue;
            }
            let _ = self.expect_punct("]", "`,` or `]`");
            break;
        }
        items
    }

    /// The one string an `instruction` or `skill` is written as.
    fn prose(&mut self) -> Option<String> {
        self.expect_punct("{", "`{` and the prose it holds")?;
        self.skip_trivia();
        let text = match self.peek() {
            Token {
                kind: Kind::Text, ..
            } => {
                let token = *self.peek();
                self.bump();
                unescape(token.text, self.diagnostics_sink(), token.from)
            }
            _ => {
                self.unexpected(&["a string of prose"]);
                util_close_brace(self);
                return None;
            }
        };
        self.skip_trivia();
        let _ = self.expect_punct("}", "`}` closing the prose");
        Some(text)
    }

    /// An `example` with no item above it, which is the one thing it can be.
    fn orphan_example(&mut self) -> Option<Item> {
        let start = self.peek().from;
        self.bump();
        if self.peek().kind == Kind::Text {
            self.bump();
        }
        if self.at_punct("{") {
            self.bump();
            util_skip_block(self);
        }
        let end = self.previous_end();
        self.report("WARP-E0006", "orphan-example", start, end, Vec::new());
        None
    }

    fn example(&mut self) -> Option<Example> {
        self.expect_keyword("example")?;
        let name_token = match self.peek() {
            Token {
                kind: Kind::Text, ..
            } => *self.peek(),
            _ => {
                self.unexpected(&["a string naming the example"]);
                return None;
            }
        };
        self.bump();
        let name = unescape(name_token.text, self.diagnostics_sink(), name_token.from);
        let (body, remark) = self.block()?;
        let close_remark = body.remark.clone();

        Some(Example {
            name,
            body,
            remark,
            close_remark,
        })
    }

    fn fields(&mut self, close: &str) -> Option<Vec<Field>> {
        let open = self.previous().from;
        let mut fields = Vec::new();

        loop {
            self.skip_trivia();
            if self.at_punct(close) {
                self.bump();
                return Some(fields);
            }
            if self.at_eof() {
                self.unclosed(close, open);
                return None;
            }
            let name = self.name()?;
            self.expect_punct(":", "`:` and a field type")?;
            let ty = self.ty();
            let remark = self.line_remark();
            fields.push(Field { name, ty, remark });
        }
    }

    fn params(&mut self) -> Option<Vec<Param>> {
        self.expect_punct("(", "`(` and the parameters")?;
        let mut params = Vec::new();
        let open = self.previous().from;

        loop {
            if self.at_punct(")") {
                self.bump();
                return Some(params);
            }
            if self.at_eof() {
                self.unclosed("(", open);
                return None;
            }
            let name = self.name()?;
            self.expect_punct(":", "`:` and the parameter's type")?;
            let ty = self.ty();
            params.push(Param { name, ty });

            if self.eat_punct(",") {
                continue;
            }
            let _ = self.expect_punct(")", "`,` or `)`");
            return Some(params);
        }
    }

    fn type_params(&mut self) -> Vec<TypeParam> {
        let mut params = Vec::new();
        if !self.at_punct("<") {
            return params;
        }
        self.bump();

        loop {
            self.skip_trivia();
            match self.peek().kind {
                Kind::Lifetime => {
                    params.push(TypeParam::Lifetime(self.peek().text.to_owned()));
                    self.bump();
                }
                Kind::TypeIdent => {
                    params.push(TypeParam::Type(self.peek().text.to_owned()));
                    self.bump();
                }
                _ => {
                    self.unexpected(&["a type parameter or a lifetime"]);
                    self.recover_to(">");
                    break;
                }
            }
            if self.eat_punct(",") {
                continue;
            }
            break;
        }

        let _ = self.expect_punct(">", "`,` or `>`");
        params
    }

    fn effect_clause(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        if !self.eat_keyword("effect") {
            return effects;
        }
        if self.expect_punct("{", "`{` and the effects").is_none() {
            return effects;
        }
        let open = self.previous().from;

        loop {
            self.skip_trivia();
            if self.at_punct("}") {
                let at = self.peek().from;
                if effects.is_empty() {
                    self.report("WARP-E0004", "empty-effect-set", open, at + 1, Vec::new());
                }
                self.bump();
                break;
            }
            if self.at_eof() {
                self.unclosed("{", open);
                break;
            }
            let effect = match self.peek().text {
                "io" => Some(Effect::Io),
                "net" => Some(Effect::Net),
                "rand" => Some(Effect::Rand),
                _ => None,
            };
            match effect {
                Some(effect) => {
                    effects.push(effect);
                    self.bump();
                }
                None => {
                    self.unexpected(&["`io`, `net` or `rand`"]);
                    self.recover_to("}");
                    continue;
                }
            }
            if self.eat_punct(",") {
                continue;
            }
        }

        effects
    }

    fn clause(&mut self, keyword: &str) -> Option<Expr> {
        if !self.eat_keyword(keyword) {
            return None;
        }
        Some(self.expression())
    }

    // --- statements ---------------------------------------------------------

    /// A block, and the remark at the end of the line its opening brace sits
    /// on, which belongs to whoever owns that `{` (the item, or the statement
    /// holding a block expression).
    fn block(&mut self) -> Option<(Block, Option<String>)> {
        self.expect_punct("{", "`{` opening a block")?;
        let open = self.previous().from;
        let header = self.line_remark();
        let mut statements = Vec::new();
        let mut value = None;
        let mut value_remark = None;
        let mut close_remark = None;

        loop {
            self.skip_trivia();
            if self.at_punct("}") {
                self.bump();
                close_remark = self.line_remark();
                break;
            }
            if self.at_eof() {
                self.unclosed("{", open);
                break;
            }

            if self.at_keyword("let") {
                statements.push(self.let_statement());
                self.end_of_statement();
                continue;
            }
            if self.at_keyword("return") {
                self.bump();
                let value = if self.at_end_of_statement() {
                    None
                } else {
                    Some(self.expression())
                };
                let remark = self.line_remark();
                statements.push(Statement::Return { value, remark });
                self.end_of_statement();
                continue;
            }
            if self.at_keyword("break") {
                self.bump();
                let remark = self.line_remark();
                statements.push(Statement::Break { remark });
                self.end_of_statement();
                continue;
            }
            if self.at_keyword("continue") {
                self.bump();
                let remark = self.line_remark();
                statements.push(Statement::Continue { remark });
                self.end_of_statement();
                continue;
            }

            let expression = self.expression();
            if self.at_punct("=") {
                self.bump();
                let value = self.expression();
                let remark = self.line_remark();
                statements.push(Statement::Assign {
                    target: expression,
                    value,
                    remark,
                });
                self.end_of_statement();
                continue;
            }
            let ended = self.at_end_of_statement();
            let remark = self.line_remark();
            self.skip_trivia();
            if self.at_punct("}") {
                value = Some(Box::new(expression));
                value_remark = remark;
                continue;
            }
            statements.push(Statement::Expr {
                value: expression,
                remark,
            });
            if !ended {
                self.unexpected(&["the end of the line"]);
                self.recover_to_line_end();
            }
        }

        Some((
            Block {
                statements,
                value,
                value_remark,
                remark: close_remark,
            },
            header,
        ))
    }

    fn let_statement(&mut self) -> Statement {
        self.expect_keyword("let");
        let mutable = self.eat_keyword("mut");
        let name = self.name().unwrap_or_default();
        let ty = if self.eat_punct(":") {
            Some(self.ty())
        } else {
            None
        };
        let _ = self.expect_punct("=", "`=` and the value the binding takes");
        let value = self.expression();
        let remark = self.line_remark();

        Statement::Let(Let {
            mutable,
            name,
            ty,
            value,
            remark,
        })
    }

    fn at_end_of_statement(&self) -> bool {
        matches!(self.peek().kind, Kind::Newline | Kind::Comment | Kind::Eof) || self.at_punct("}")
    }

    /// One statement per line (R3), so anything else after it is unexpected.
    fn end_of_statement(&mut self) {
        if self.at_end_of_statement() {
            return;
        }
        self.unexpected(&["the end of the line"]);
        self.recover_to_line_end();
    }

    // --- expressions --------------------------------------------------------

    fn expression(&mut self) -> Expr {
        self.or()
    }

    fn or(&mut self) -> Expr {
        let mut left = self.and();
        while self.eat_punct("||") {
            let right = self.and();
            left = Expr::Or(Box::new(left), Box::new(right));
        }
        left
    }

    fn and(&mut self) -> Expr {
        let mut left = self.bit_or();
        while self.eat_punct("&&") {
            let right = self.bit_or();
            left = Expr::And(Box::new(left), Box::new(right));
        }
        left
    }

    fn bit_or(&mut self) -> Expr {
        self.binary(Self::bit_xor, &[("|", BinaryOp::BitOr)])
    }

    fn bit_xor(&mut self) -> Expr {
        self.binary(Self::bit_and, &[("^", BinaryOp::BitXor)])
    }

    fn bit_and(&mut self) -> Expr {
        self.binary(Self::equality, &[("&", BinaryOp::BitAnd)])
    }

    fn equality(&mut self) -> Expr {
        self.binary(
            Self::comparison,
            &[("==", BinaryOp::Eq), ("!=", BinaryOp::Ne)],
        )
    }

    fn comparison(&mut self) -> Expr {
        self.binary(
            Self::shift,
            &[
                ("<=", BinaryOp::Le),
                (">=", BinaryOp::Ge),
                ("<", BinaryOp::Lt),
                (">", BinaryOp::Gt),
            ],
        )
    }

    fn shift(&mut self) -> Expr {
        self.binary(
            Self::additive,
            &[("<<", BinaryOp::Shl), (">>", BinaryOp::Shr)],
        )
    }

    fn additive(&mut self) -> Expr {
        self.binary(
            Self::multiplicative,
            &[("+", BinaryOp::Add), ("-", BinaryOp::Sub)],
        )
    }

    fn multiplicative(&mut self) -> Expr {
        self.binary(
            Self::cast,
            &[
                ("*", BinaryOp::Mul),
                ("/", BinaryOp::Div),
                ("%", BinaryOp::Rem),
            ],
        )
    }

    /// A left-associative level; comparison is non-associative and uses `binary_once`.
    fn binary(&mut self, next: fn(&mut Self) -> Expr, operators: &[(&str, BinaryOp)]) -> Expr {
        let mut left = next(self);
        while let Some(op) = operators
            .iter()
            .find(|(text, _)| self.at_punct(text))
            .map(|(_, op)| *op)
        {
            self.bump();
            let right = next(self);
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
        }
        left
    }

    fn cast(&mut self) -> Expr {
        let mut value = self.unary();
        while self.at_keyword("as") {
            self.bump();
            let ty = self.atom_ty();
            value = Expr::Cast {
                value: Box::new(value),
                ty,
            };
        }
        value
    }

    fn unary(&mut self) -> Expr {
        if self.at_keyword("try") {
            // `try` applies to the whole expression to its right (§5), so its
            // operand is an or-expression rather than a unary one: `try a + b`
            // is `try (a + b)`.
            self.bump();
            return Expr::Try(Box::new(self.or()));
        }
        if self.at_punct("!") {
            self.bump();
            return Expr::Not(Box::new(self.unary()));
        }
        if self.at_punct("-") {
            self.bump();
            return Expr::Neg(Box::new(self.unary()));
        }
        if self.at_punct("*") {
            self.bump();
            return Expr::Deref(Box::new(self.unary()));
        }
        if self.at_punct("&") {
            self.bump();
            if self.eat_keyword("mut") {
                return Expr::BorrowMut(Box::new(self.unary()));
            }
            return Expr::Borrow(Box::new(self.unary()));
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Expr {
        let mut value = self.primary();

        loop {
            if self.at_punct("(") {
                let args = self.arguments();
                value = Expr::Call {
                    callee: Box::new(value),
                    type_args: Vec::new(),
                    args,
                };
                continue;
            }
            if self.at_punct("[") {
                self.bump();
                let index = self.expression();
                let _ = self.expect_punct("]", "`]` after the index");
                value = Expr::Index {
                    base: Box::new(value),
                    index: Box::new(index),
                };
                continue;
            }
            if self.at_punct(".") {
                self.bump();
                match self.peek().kind {
                    Kind::Ident => {
                        let name = self.peek().text.to_owned();
                        self.bump();
                        value = Expr::Field {
                            base: Box::new(value),
                            name,
                        };
                    }
                    Kind::Int => {
                        let index = self.peek().text.replace('_', "").parse().unwrap_or(0);
                        self.bump();
                        value = Expr::TupleIndex {
                            base: Box::new(value),
                            index,
                        };
                    }
                    _ => {
                        self.unexpected(&["a field name or a tuple index after `.`"]);
                        break;
                    }
                }
                continue;
            }
            if self.at_punct("::")
                && self
                    .tokens
                    .get(self.at + 1)
                    .is_some_and(|token| matches!(token.kind, Kind::Ident | Kind::TypeIdent))
            {
                self.bump();
                let segment = self.peek().text.to_owned();
                self.bump();
                value = match value {
                    Expr::Name(first) => Expr::Path(vec![first, segment]),
                    Expr::Path(mut segments) => {
                        segments.push(segment);
                        Expr::Path(segments)
                    }
                    other => other,
                };
                continue;
            }
            if self.at_punct("::") && self.tokens.get(self.at + 1).is_some_and(|t| t.text == "<") {
                self.bump();
                self.bump();
                let mut type_args = Vec::new();
                loop {
                    type_args.push(self.ty());
                    if self.eat_punct(",") {
                        continue;
                    }
                    break;
                }
                let _ = self.expect_punct(">", "`,` or `>`");
                let args = self.arguments();
                value = Expr::Call {
                    callee: Box::new(value),
                    type_args,
                    args,
                };
                continue;
            }
            break;
        }

        value
    }

    fn arguments(&mut self) -> Vec<Expr> {
        let mut args = Vec::new();
        if self.expect_punct("(", "`(` and the arguments").is_none() {
            return args;
        }
        if self.eat_punct(")") {
            return args;
        }

        loop {
            args.push(self.expression());
            if self.eat_punct(",") {
                continue;
            }
            let _ = self.expect_punct(")", "`,` or `)`");
            return args;
        }
    }

    fn primary(&mut self) -> Expr {
        let token = *self.peek();

        match token.kind {
            Kind::Int => {
                self.bump();
                Expr::Int(integer(token.text))
            }
            Kind::Float => {
                self.bump();
                Expr::Float(float(token.text))
            }
            Kind::Text => {
                self.bump();
                Expr::String(self.string_parts(token))
            }
            Kind::Keyword if token.text == "true" || token.text == "false" => {
                self.bump();
                Expr::Bool(token.text == "true")
            }
            Kind::Keyword if token.text == "if" => self.if_expression(),
            Kind::Keyword if token.text == "while" => {
                self.bump();
                let condition = self.expression();
                let body = self.body_block();
                Expr::While {
                    condition: Box::new(condition),
                    body,
                }
            }
            Kind::Keyword if token.text == "for" => {
                self.bump();
                let pattern = self.pattern();
                let _ = self.expect_keyword("in");
                let iterable = self.expression();
                let body = self.body_block();
                Expr::For {
                    pattern,
                    iterable: Box::new(iterable),
                    body,
                }
            }
            Kind::Keyword if token.text == "match" => self.match_expression(),
            Kind::Keyword if token.text == "error" => {
                self.bump();
                let name = self.type_name().unwrap_or_default();
                let fields = if self.at_punct("{") {
                    self.bump();
                    self.init_list().unwrap_or_default()
                } else {
                    Vec::new()
                };
                Expr::ErrorLit { name, fields }
            }
            Kind::Punct if token.text == "(" => {
                self.bump();
                if self.eat_punct(")") {
                    return Expr::Unit;
                }
                let first = self.expression();
                if self.eat_punct(",") {
                    let mut items = vec![first];
                    loop {
                        if self.at_punct(")") {
                            self.bump();
                            break;
                        }
                        items.push(self.expression());
                        if self.eat_punct(",") {
                            continue;
                        }
                        let _ = self.expect_punct(")", "`,` or `)`");
                        break;
                    }
                    return Expr::Tuple(items);
                }
                let _ = self.expect_punct(")", "`)`");
                first
            }
            Kind::Punct if token.text == "{" => Expr::Block(self.body_block()),
            Kind::TypeIdent => {
                self.bump();
                if self.at_punct("{") {
                    self.bump();
                    let fields = self.init_list().unwrap_or_default();
                    return Expr::StructLit {
                        name: token.text.to_owned(),
                        fields,
                    };
                }
                Expr::Name(token.text.to_owned())
            }
            Kind::Ident => Expr::Name(self.name().unwrap_or_default()),
            _ => {
                self.unexpected(&["an expression"]);
                self.recover_to_line_end();
                Expr::Unit
            }
        }
    }

    fn if_expression(&mut self) -> Expr {
        let _ = self.expect_keyword("if");
        let condition = self.expression();
        let then = self.body_block();

        let otherwise = if self.eat_keyword("else") {
            if self.at_keyword("if") {
                Some(Box::new(self.if_expression()))
            } else {
                Some(Box::new(Expr::Block(self.body_block())))
            }
        } else {
            None
        };

        Expr::If {
            condition: Box::new(condition),
            then,
            otherwise,
        }
    }

    /// A block in expression position: the remark on its opening line belongs
    /// to no node the tree names, so it is misplaced rather than lost (§2.1).
    fn body_block(&mut self) -> Block {
        match self.block() {
            Some((block, header)) => {
                self.claim_or_misplace(header);
                block
            }
            None => Block {
                statements: Vec::new(),
                value: None,
                value_remark: None,
                remark: None,
            },
        }
    }

    fn match_expression(&mut self) -> Expr {
        let _ = self.expect_keyword("match");
        let scrutinee = self.expression();
        let mut arms = Vec::new();

        if self.expect_punct("{", "`{` opening the arms").is_none() {
            return Expr::Match {
                scrutinee: Box::new(scrutinee),
                arms,
            };
        }
        let open = self.previous().from;

        loop {
            self.skip_trivia();
            if self.at_punct("}") {
                self.bump();
                break;
            }
            if self.at_eof() {
                self.unclosed("{", open);
                break;
            }
            let pattern = self.pattern();
            if self.expect_punct("=>", "`=>` after the pattern").is_none() {
                self.recover_to("}");
                continue;
            }
            let value = self.expression();
            let remark = self.line_remark();
            arms.push(Arm {
                pattern,
                value,
                remark,
            });
        }

        Expr::Match {
            scrutinee: Box::new(scrutinee),
            arms,
        }
    }

    fn init_list(&mut self) -> Option<Vec<(String, Expr)>> {
        let open = self.previous().from;
        let mut fields = Vec::new();

        loop {
            self.skip_trivia();
            if self.at_punct("}") {
                self.bump();
                return Some(fields);
            }
            if self.at_eof() {
                self.unclosed("{", open);
                return None;
            }
            let name = self.name()?;
            self.expect_punct(":", "`:` and the field's value")?;
            let value = self.expression();
            fields.push((name, value));
            self.skip_trivia();
            if self.eat_punct(",") {
                continue;
            }
            if self.at_punct("}") {
                continue;
            }
            let _ = self.expect_punct("}", "`,` or `}`");
            return Some(fields);
        }
    }

    // --- patterns -----------------------------------------------------------

    fn pattern(&mut self) -> Pattern {
        let token = *self.peek();

        match token.kind {
            Kind::Ident if token.text == "_" => {
                self.bump();
                Pattern::Wild
            }
            Kind::Ident => {
                // A `::` after a lower-case name makes it the first segment of a
                // path that names a case; without one the name binds (§6).
                if self.at_offset(1, "::") {
                    self.bump();
                    let path = self.variant_path(vec![token.text.to_owned()]);
                    Pattern::Variant {
                        path,
                        fields: self.variant_fields(),
                    }
                } else {
                    self.bump();
                    Pattern::Bind(token.text.to_owned())
                }
            }
            Kind::TypeIdent => {
                self.bump();
                let path = self.variant_path(vec![token.text.to_owned()]);
                Pattern::Variant {
                    path,
                    fields: self.variant_fields(),
                }
            }
            Kind::Punct if token.text == "(" => {
                self.bump();
                let mut items = Vec::new();
                loop {
                    if self.at_punct(")") {
                        self.bump();
                        break;
                    }
                    items.push(self.pattern());
                    if self.eat_punct(",") {
                        continue;
                    }
                    let _ = self.expect_punct(")", "`,` or `)`");
                    break;
                }
                Pattern::Tuple(items)
            }
            Kind::Int => {
                self.bump();
                Pattern::Lit(Lit::Int(integer(token.text)))
            }
            Kind::Float => {
                self.bump();
                Pattern::Lit(Lit::Float(float(token.text)))
            }
            Kind::Text => {
                self.bump();
                Pattern::Lit(Lit::String(unescape(
                    token.text,
                    self.diagnostics_sink(),
                    token.from,
                )))
            }
            Kind::Keyword if token.text == "true" || token.text == "false" => {
                self.bump();
                Pattern::Lit(Lit::Bool(token.text == "true"))
            }
            _ => {
                self.unexpected(&["a pattern"]);
                self.recover_to_line_end();
                Pattern::Wild
            }
        }
    }

    // --- types --------------------------------------------------------------

    /// The rest of a case's path: `path , "::" , TYPE_IDENT` (§6). Every segment
    /// but the last names a module; the last names the case in it.
    fn variant_path(&mut self, mut path: Vec<String>) -> Vec<String> {
        while self.at_punct("::") {
            self.bump();
            if self.at_type_ident() {
                path.push(self.peek().text.to_owned());
                self.bump();
                break;
            }
            match self.name() {
                Some(segment) => path.push(segment),
                None => break,
            }
        }
        path
    }

    /// The fields a case pattern names, when it names them (§6).
    fn variant_fields(&mut self) -> Option<Vec<(String, Option<Pattern>)>> {
        if !self.at_punct("{") {
            return None;
        }
        self.bump();
        let mut fields = Vec::new();
        let open = self.previous().from;
        loop {
            self.skip_trivia();
            if self.at_punct("}") {
                self.bump();
                break;
            }
            if self.at_eof() {
                self.unclosed("{", open);
                break;
            }
            let name = match self.name() {
                Some(name) => name,
                None => {
                    self.recover_to("}");
                    break;
                }
            };
            let pattern = if self.eat_punct(":") {
                Some(self.pattern())
            } else {
                None
            };
            fields.push((name, pattern));
            self.skip_trivia();
            self.eat_punct(",");
        }
        Some(fields)
    }

    fn ty(&mut self) -> Ty {
        let mut atoms = vec![self.atom_ty()];
        while self.at_punct("|") {
            self.bump();
            atoms.push(self.atom_ty());
        }
        if atoms.len() == 1 {
            atoms.remove(0)
        } else {
            Ty::Union(atoms)
        }
    }

    fn atom_ty(&mut self) -> Ty {
        if self.at_punct("&") {
            self.bump();
            let lifetime = if self.peek().kind == Kind::Lifetime {
                let lifetime = self.peek().text.to_owned();
                self.bump();
                Some(lifetime)
            } else {
                None
            };
            if self.eat_keyword("mut") {
                return Ty::RefMut {
                    lifetime,
                    ty: Box::new(self.atom_ty()),
                };
            }
            return Ty::Ref {
                lifetime,
                ty: Box::new(self.atom_ty()),
            };
        }

        if self.at_keyword("fn") {
            self.bump();
            return Ty::Fn {
                params: self.type_list(),
                returns: Box::new({
                    let _ = self.expect_punct("->", "`->` and the return type");
                    self.ty()
                }),
            };
        }

        if self.at_punct("(") {
            self.bump();
            if self.eat_punct(")") {
                return Ty::Unit;
            }
            let mut items = vec![self.ty()];
            if self.eat_punct(",") {
                loop {
                    if self.at_punct(")") {
                        self.bump();
                        return Ty::Tuple(items);
                    }
                    items.push(self.ty());
                    if self.eat_punct(",") {
                        continue;
                    }
                    let _ = self.expect_punct(")", "`,` or `)`");
                    return Ty::Tuple(items);
                }
            }
            let _ = self.expect_punct(")", "`)`");
            return items.remove(0);
        }

        match self.peek().kind {
            Kind::TypeIdent => {
                let name = self.peek().text.to_owned();
                self.bump();
                if let Some(prim) = Prim::named(&name) {
                    return Ty::Prim(prim);
                }
                let args = self.type_args();
                Ty::Named {
                    path: vec![name],
                    args,
                }
            }
            Kind::Ident => {
                let mut path = vec![self.peek().text.to_owned()];
                self.bump();
                while self.at_punct("::") {
                    self.bump();
                    match self.peek().kind {
                        Kind::TypeIdent => {
                            path.push(self.peek().text.to_owned());
                            self.bump();
                        }
                        _ => {
                            self.unexpected(&["a type name after `::`"]);
                            break;
                        }
                    }
                }
                let args = self.type_args();
                Ty::Named { path, args }
            }
            _ => {
                self.unexpected(&["a type"]);
                self.recover_to_line_end();
                Ty::Unit
            }
        }
    }

    fn type_args(&mut self) -> Vec<Ty> {
        let mut args = Vec::new();
        if !self.at_punct("<") {
            return args;
        }
        self.bump();
        loop {
            args.push(self.ty());
            if self.eat_punct(",") {
                continue;
            }
            break;
        }
        let _ = self.expect_punct(">", "`,` or `>`");
        args
    }

    fn type_list(&mut self) -> Vec<Ty> {
        let mut types = Vec::new();
        if self
            .expect_punct("(", "`(` and the parameter types")
            .is_none()
        {
            return types;
        }
        if self.eat_punct(")") {
            return types;
        }
        loop {
            types.push(self.ty());
            if self.eat_punct(",") {
                continue;
            }
            let _ = self.expect_punct(")", "`,` or `)`");
            return types;
        }
    }

    // --- strings ------------------------------------------------------------

    /// The parts of a string literal, with each interpolation parsed as an expression.
    fn string_parts(&mut self, token: Token<'a>) -> Vec<StringPart> {
        let inner_from = token.from + 1;
        let inner_to = token.to.saturating_sub(1);
        let inner =
            &self.source[inner_from.min(self.source.len())..inner_to.min(self.source.len())];
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut chars = inner.char_indices().peekable();

        while let Some((offset, character)) = chars.next() {
            let at = inner_from + offset;
            match character {
                '\\' => {
                    let (resolved, taken) = escape(&inner[offset + 1..]);
                    text.push_str(&resolved);
                    for _ in 0..taken {
                        chars.next();
                    }
                }
                '{' if chars.peek().map(|(_, c)| *c) == Some('{') => {
                    chars.next();
                    text.push('{');
                }
                '}' if chars.peek().map(|(_, c)| *c) == Some('}') => {
                    chars.next();
                    text.push('}');
                }
                '{' => {
                    let start = offset + 1;
                    let Some(end) = balanced(inner, start) else {
                        self.report(
                            "WARP-E0020",
                            "unclosed-delimiter",
                            at,
                            token.to,
                            vec![("delimiter", "{".to_owned()), ("at", at.to_string())],
                        );
                        break;
                    };
                    if !text.is_empty() {
                        parts.push(StringPart::Text(std::mem::take(&mut text)));
                    }
                    parts.push(StringPart::Expr(
                        self.interpolated(inner_from + start, &inner[start..end]),
                    ));
                    while let Some((next, _)) = chars.peek() {
                        if *next <= end {
                            chars.next();
                        } else {
                            break;
                        }
                    }
                }
                other => text.push(other),
            }
        }

        if !text.is_empty() {
            parts.push(StringPart::Text(text));
        }
        parts
    }

    /// An expression inside `{ }`, lexed and parsed on its own.
    fn interpolated(&mut self, base: usize, inner: &str) -> Expr {
        let (tokens, diagnostics) = lexer::lex(self.file, inner);
        for diagnostic in diagnostics {
            self.diagnostics.push(diagnostic.shifted(base));
        }
        let tokens: Vec<Token> = tokens
            .into_iter()
            .map(|token| Token {
                from: token.from + base,
                to: token.to + base,
                ..token
            })
            .collect();

        let mut sub = Parser {
            file: self.file,
            source: self.source,
            tokens: &tokens,
            at: 0,
            diagnostics: Vec::new(),
        };
        sub.skip_trivia();
        let expression = sub.expression();
        self.diagnostics.extend(sub.diagnostics);
        expression
    }

    // --- doc text and remarks -----------------------------------------------

    /// The doc text above an item: a run of `//` lines with no blank line after it.
    fn doc_text(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        let mut probe = self.at;

        while let Some(Token {
            kind: Kind::Comment,
            text,
            ..
        }) = self.tokens.get(probe).copied()
        {
            if !self.starts_line(probe) {
                break;
            }
            lines.push(text.trim_start_matches('/').trim().to_owned());
            probe += 1;

            if self.tokens.get(probe).map(|t| t.kind) != Some(Kind::Newline) {
                lines.clear();
                break;
            }
            probe += 1;
            if self.tokens.get(probe).map(|t| t.kind) == Some(Kind::Newline) {
                lines.clear();
                break;
            }
        }

        if lines.is_empty() {
            return lines;
        }

        let next = self.tokens.get(probe).copied();
        let is_item = match next {
            Some(Token {
                kind: Kind::Keyword,
                text,
                ..
            }) => ITEM_KEYWORDS.contains(&text) || text == "pub",
            _ => false,
        };

        if !is_item {
            return Vec::new();
        }

        self.at = probe;
        lines
    }

    /// Whether the token at `index` is the first on its line.
    fn starts_line(&self, index: usize) -> bool {
        match index.checked_sub(1).and_then(|i| self.tokens.get(i)) {
            Some(token) => token.kind == Kind::Newline,
            None => true,
        }
    }

    /// Consumes newlines and comments, classifying each comment (§2.1).
    fn skip_trivia(&mut self) {
        loop {
            match self.peek().kind {
                Kind::Newline => self.bump(),
                Kind::Comment => {
                    // Reached only by a comment no node claimed: one that is not
                    // doc text above an item and does not end a line a node owns.
                    let token = *self.peek();
                    self.report(
                        "WARP-E0003",
                        "misplaced-comment",
                        token.from,
                        token.to,
                        Vec::new(),
                    );
                    self.bump();
                }
                _ => break,
            }
        }
    }

    fn skip_newlines(&mut self) {
        while self.peek().kind == Kind::Newline {
            self.bump();
        }
    }

    /// Whether a comment at the current token ends a line that has code on it.
    fn remark_here(&self) -> bool {
        let line_start = self.source[..self.peek().from]
            .rfind('\n')
            .map_or(0, |at| at + 1);
        self.source[line_start..self.peek().from]
            .trim()
            .is_empty()
            .not()
    }

    // --- diagnostics and recovery -------------------------------------------

    /// The remark at the end of the line just parsed, if there is one.
    ///
    /// Called by the node that owns the line, before anything else can consume
    /// the comment ([decision 0006]).
    ///
    /// [decision 0006]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0006-a-remark-belongs-to-the-node-it-ends.md
    fn line_remark(&mut self) -> Option<String> {
        if self.peek().kind != Kind::Comment || !self.remark_here() {
            return None;
        }
        let token = *self.peek();
        self.bump();
        Some(token.text.trim_start_matches('/').trim().to_owned())
    }

    /// A remark on a line no node owns is misplaced (§2.1, decision 0006).
    fn claim_or_misplace(&mut self, remark: Option<String>) {
        if let Some(remark) = remark {
            self.report(
                "WARP-E0003",
                "misplaced-comment",
                self.previous().from,
                self.previous().to,
                vec![("remark", remark)],
            );
        }
    }

    fn report(
        &mut self,
        code: &'static str,
        template: &'static str,
        from: usize,
        to: usize,
        params: Vec<(&'static str, String)>,
    ) {
        self.diagnostics.push(Diagnostic::with_params(
            code, template, self.file, from, to, params,
        ));
    }

    fn unexpected(&mut self, allowed: &[&str]) {
        let token = *self.peek();
        let found = if token.kind == Kind::Eof {
            "the end of the file".to_owned()
        } else {
            token.text.to_owned()
        };
        self.report(
            "WARP-E0019",
            "unexpected-token",
            token.from,
            token.to,
            vec![("allowed", allowed.join(" or ")), ("found", found)],
        );
    }

    fn unclosed(&mut self, delimiter: &str, at: usize) {
        let end = self.source.len();
        self.report(
            "WARP-E0020",
            "unclosed-delimiter",
            at,
            end,
            vec![("delimiter", delimiter.to_owned()), ("at", at.to_string())],
        );
    }

    /// Skips to the next line, which is where the next statement starts.
    fn recover_to_line_end(&mut self) {
        while !matches!(self.peek().kind, Kind::Newline | Kind::Eof) {
            self.bump();
        }
    }

    /// Skips to a token, which closes the construct being abandoned.
    fn recover_to(&mut self, punct: &str) {
        while !self.at_eof() {
            if self.at_punct(punct) {
                self.bump();
                return;
            }
            self.bump();
        }
    }

    /// Skips whatever is left of a failed item, to the next one.
    fn recover(&mut self) {
        self.recover_to_line_end();
        loop {
            if self.at_eof() {
                return;
            }
            self.skip_trivia();
            if self.at_eof() {
                return;
            }
            let starts_item = matches!(
                self.peek().text,
                "pub"
                    | "fn"
                    | "type"
                    | "error"
                    | "const"
                    | "primitive"
                    | "instruction"
                    | "skill"
                    | "example"
            ) && self.starts_line(self.at);
            if starts_item {
                return;
            }
            self.recover_to_line_end();
        }
    }

    // --- token helpers ------------------------------------------------------

    fn peek(&self) -> &Token<'a> {
        self.tokens.get(self.at).unwrap_or(&EOF)
    }

    fn previous(&self) -> Token<'a> {
        self.tokens
            .get(self.at.saturating_sub(1))
            .copied()
            .unwrap_or(EOF)
    }

    fn previous_end(&self) -> usize {
        self.previous().to
    }

    fn bump(&mut self) {
        if self.at < self.tokens.len() {
            self.at += 1;
        }
    }

    fn at_eof(&self) -> bool {
        self.peek().kind == Kind::Eof
    }

    fn at_keyword(&self, keyword: &str) -> bool {
        let token = self.peek();
        token.kind == Kind::Keyword && token.text == keyword
    }

    fn at_punct(&self, punct: &str) -> bool {
        let token = self.peek();
        token.kind == Kind::Punct && token.text == punct
    }

    fn at_offset(&self, offset: usize, punct: &str) -> bool {
        self.tokens
            .get(self.at + offset)
            .is_some_and(|token| token.kind == Kind::Punct && token.text == punct)
    }

    fn at_type_ident(&self) -> bool {
        self.peek().kind == Kind::TypeIdent
    }

    fn eat_keyword(&mut self, keyword: &str) -> bool {
        if self.at_keyword(keyword) {
            self.bump();
            return true;
        }
        false
    }

    fn eat_punct(&mut self, punct: &str) -> bool {
        if self.at_punct(punct) {
            self.bump();
            return true;
        }
        false
    }

    fn expect_keyword(&mut self, keyword: &str) -> Option<Token<'a>> {
        if self.at_keyword(keyword) {
            let token = *self.peek();
            self.bump();
            return Some(token);
        }
        self.unexpected(&[&format!("`{keyword}`")]);
        None
    }

    fn expect_punct(&mut self, punct: &str, allowed: &str) -> Option<Token<'a>> {
        if self.at_punct(punct) {
            let token = *self.peek();
            self.bump();
            return Some(token);
        }
        self.unexpected(&[allowed]);
        None
    }

    fn name(&mut self) -> Option<String> {
        if self.peek().kind == Kind::Ident {
            let name = self.peek().text.to_owned();
            self.bump();
            return Some(name);
        }
        self.unexpected(&["a name"]);
        None
    }

    fn type_name(&mut self) -> Option<String> {
        if self.peek().kind == Kind::TypeIdent {
            let name = self.peek().text.to_owned();
            self.bump();
            return Some(name);
        }
        self.unexpected(&["a type name"]);
        None
    }

    /// A path such as `a::b::c`, as a module declaration or a name writes it.
    fn path(&mut self) -> Vec<String> {
        let mut path = Vec::new();
        loop {
            self.skip_newlines();
            match self.name() {
                Some(segment) => path.push(segment),
                None => break,
            }
            if !self.eat_punct("::") {
                break;
            }
        }
        path
    }

    fn diagnostics_sink(&mut self) -> &mut Vec<Diagnostic> {
        &mut self.diagnostics
    }
}

const EOF: Token<'static> = Token {
    kind: Kind::Eof,
    text: "",
    from: 0,
    to: 0,
};

// --- helpers ----------------------------------------------------------------

trait BoolNot {
    fn not(self) -> bool;
}

impl BoolNot for bool {
    fn not(self) -> bool {
        !self
    }
}

/// The index just past the `}` that closes the `{` at `start`, if there is one.
fn balanced(source: &str, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut escaped = false;
    for (offset, character) in source[start..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' if depth == 0 => return Some(start + offset),
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// One escape, resolved, and how many bytes of the source it consumed.
fn escape(rest: &str) -> (String, usize) {
    let mut chars = rest.char_indices();
    let Some((_, first)) = chars.next() else {
        return (String::new(), 0);
    };

    match first {
        '\\' => ("\\".to_owned(), 1),
        '"' => ("\"".to_owned(), 1),
        'n' => ("\n".to_owned(), 1),
        'r' => ("\r".to_owned(), 1),
        't' => ("\t".to_owned(), 1),
        '0' => ("\0".to_owned(), 1),
        'u' => {
            let Some((brace, '{')) = chars.next() else {
                return (String::new(), 1);
            };
            let digits_start = brace + 1;
            let end = rest[digits_start..].find('}').map(|at| digits_start + at);
            match end.and_then(|end| {
                let digits = &rest[digits_start..end];
                let value = u32::from_str_radix(digits, 16).ok()?;
                Some((char::from_u32(value)?, end))
            }) {
                Some((character, end)) => (character.to_string(), end + 1),
                None => (String::new(), 1),
            }
        }
        _ => (first.to_string(), 0),
    }
}

/// A string's text with its escapes resolved.
fn unescape(text: &str, _diagnostics: &mut Vec<Diagnostic>, _at: usize) -> String {
    let inner = text.trim_matches('"');
    let mut out = String::new();
    let mut chars = inner.chars().enumerate();
    while let Some((offset, character)) = chars.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        let (resolved, taken) = escape(&inner[offset + 1..]);
        out.push_str(&resolved);
        for _ in 0..taken {
            chars.next();
        }
    }
    out
}

/// An integer literal, read from its base, as large as it can be.
fn integer(text: &str) -> u128 {
    let clean = text.replace('_', "");
    let (digits, base) = if let Some(rest) = clean.strip_prefix("0x") {
        (rest, 16)
    } else if let Some(rest) = clean.strip_prefix("0o") {
        (rest, 8)
    } else if let Some(rest) = clean.strip_prefix("0b") {
        (rest, 2)
    } else {
        (clean.as_str(), 10)
    };
    u128::from_str_radix(digits, base).unwrap_or(u128::MAX)
}

/// A float literal, as the value it reads back as.
fn float(text: &str) -> Float {
    Float::of(text.replace('_', "").parse().unwrap_or_default())
}

fn util_close_brace(parser: &mut Parser) {
    parser.recover_to("}");
}

fn util_skip_block(parser: &mut Parser) {
    let mut depth = 1usize;
    while !parser.at_eof() {
        if parser.at_punct("{") {
            depth += 1;
        } else if parser.at_punct("}") {
            depth -= 1;
            if depth == 0 {
                parser.bump();
                return;
            }
        }
        parser.bump();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(source: &str) -> (File, Vec<Diagnostic>) {
        let (tokens, lexical) = lexer::lex("a.warp", source);
        assert!(lexical.is_empty(), "{lexical:?}");
        parse("a.warp", source, &tokens)
    }

    fn clean(source: &str) -> File {
        let (file, diagnostics) = parsed(source);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        file
    }

    fn codes(source: &str) -> Vec<&'static str> {
        parsed(source)
            .1
            .into_iter()
            .map(|diagnostic| diagnostic.code)
            .collect()
    }

    fn function(source: &str) -> Fn {
        match clean(source).items.remove(0) {
            Item::Fn(function) => function,
            other => panic!("expected a function, got {other:?}"),
        }
    }

    #[test]
    fn a_file_is_its_module_and_its_items() {
        let file = clean("module a::b\n\nfn f() -> Unit {\n    ()\n}\n");

        assert_eq!(file.module, ["a", "b"]);
        assert_eq!(file.items.len(), 1);
    }

    #[test]
    fn a_file_without_a_module_declaration_says_so() {
        assert_eq!(codes("fn f() -> Unit {\n    ()\n}\n"), ["WARP-E0016"]);
    }

    #[test]
    fn a_signature_carries_every_clause_in_its_order() {
        let function = function(
            "module a\n\nfn f(x: Int, y: &Bytes) -> Int effect {io, rand} requires x > 0 ensures x >= 1 {\n    x\n}\n",
        );

        assert_eq!(function.name, "f");
        assert_eq!(function.params.len(), 2);
        assert_eq!(
            function.params[1].ty,
            Ty::Ref {
                lifetime: None,
                ty: Box::new(Ty::Prim(Prim::Bytes))
            }
        );
        assert_eq!(function.returns, Ty::Prim(Prim::Int));
        assert_eq!(function.effects, [Effect::Io, Effect::Rand]);
        assert!(matches!(
            function.requires,
            Some(Expr::Binary {
                op: BinaryOp::Gt,
                ..
            })
        ));
        assert!(matches!(
            function.ensures,
            Some(Expr::Binary {
                op: BinaryOp::Ge,
                ..
            })
        ));
    }

    #[test]
    fn a_union_return_type_names_its_errors() {
        let function = function("module a\n\nfn f() -> Int | BadMagic | ShortBuffer {\n    0\n}\n");

        assert_eq!(
            function.returns,
            Ty::Union(vec![
                Ty::Prim(Prim::Int),
                Ty::Named {
                    path: vec!["BadMagic".to_owned()],
                    args: Vec::new()
                },
                Ty::Named {
                    path: vec!["ShortBuffer".to_owned()],
                    args: Vec::new()
                },
            ])
        );
    }

    #[test]
    fn types_cover_references_generics_fn_and_tuples() {
        let function = function(
            "module a\n\nfn f<'a, T>(a: &'a mut List<T>, b: fn(Int) -> Bool, c: (Int, U32), d: lexer::Token<T>) -> () {\n    ()\n}\n",
        );

        assert_eq!(
            function.type_params,
            [
                TypeParam::Lifetime("'a".to_owned()),
                TypeParam::Type("T".to_owned())
            ]
        );
        assert!(matches!(
            function.params[0].ty,
            Ty::RefMut {
                lifetime: Some(_),
                ..
            }
        ));
        assert!(matches!(function.params[1].ty, Ty::Fn { .. }));
        assert!(matches!(function.params[2].ty, Ty::Tuple(_)));
        assert_eq!(function.returns, Ty::Unit);
    }

    #[test]
    fn a_type_item_is_a_struct_or_an_enum() {
        let file = clean(
            "module a\n\ntype Point {\n    x: Int\n    y: Int\n}\n\ntype Shape {\n    Dot {\n        at: Point\n    }\n    Empty\n}\n",
        );

        match &file.items[0] {
            Item::Type(item) => {
                assert_eq!(item.fields.len(), 2);
                assert!(item.variants.is_empty());
            }
            other => panic!("{other:?}"),
        }
        match &file.items[1] {
            Item::Type(item) => {
                assert!(item.fields.is_empty());
                assert_eq!(item.variants.len(), 2);
                assert_eq!(item.variants[0].fields.len(), 1);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_type_body_that_mixes_fields_and_variants_is_reported() {
        assert_eq!(
            codes("module a\n\ntype X {\n    a: Int\n    B\n}\n"),
            ["WARP-E0005"]
        );
    }

    #[test]
    fn the_other_item_forms_parse() {
        let file = clean(
            "module a\n\nerror ShortBuffer\n\nerror BadMagic {\n    got: U32\n}\n\nconst n: U32 = 0x5741\n\nprimitive fn read_file(path: &String) -> Bytes | IoError effect {io}\n\ninstruction be_careful {\n    \"Read the bytes before trusting the header.\"\n}\n\nskill parse_first for [n] {\n    \"Parse the header before the body.\"\n}\n",
        );

        assert_eq!(file.items.len(), 6);
        assert!(matches!(file.items[0], Item::Error(_)));
        assert!(matches!(file.items[1], Item::Error(_)));
        assert!(matches!(file.items[2], Item::Const(_)));
        assert!(matches!(file.items[3], Item::Primitive(_)));
        match &file.items[4] {
            Item::Instruction(item) => assert!(item.items.is_empty()),
            other => panic!("{other:?}"),
        }
        match &file.items[5] {
            Item::Skill(item) => assert_eq!(item.items, ["n"]),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_fn_without_a_body_is_missing_one() {
        assert_eq!(codes("module a\n\nfn f() -> Unit\n"), ["WARP-E0008"]);
    }

    #[test]
    fn an_empty_effect_set_is_a_second_spelling() {
        assert_eq!(
            codes("module a\n\nfn f() -> Unit effect {} {\n    ()\n}\n"),
            ["WARP-E0004"]
        );
    }

    #[test]
    fn an_example_binds_to_the_item_above_it() {
        let file = clean(
            "module a

fn f() -> Int {
    2
}

example \"doubles\" {
    std::assert(f() == 2)
}
",
        );

        let Item::Fn(function) = &file.items[0] else {
            panic!("{:?}", file.items);
        };
        assert_eq!(function.examples.len(), 1, "{function:?}");
        assert_eq!(function.examples[0].name, "doubles");
        assert!(matches!(
            function.examples[0].body.value.as_deref(),
            Some(Expr::Call { .. })
        ));
    }

    #[test]
    fn an_example_with_no_item_above_it_is_an_orphan() {
        assert_eq!(
            codes("module a\n\nexample \"nothing\" {\n    ()\n}\n"),
            ["WARP-E0006"]
        );
    }

    #[test]
    fn doc_text_belongs_to_the_item_below_it() {
        let function = function(
            "module a\n\n// The first line.\n// The second.\nfn f() -> Unit {\n    ()\n}\n",
        );

        assert_eq!(function.doc, ["The first line.", "The second."]);
    }

    #[test]
    fn doc_text_separated_by_a_blank_line_is_misplaced() {
        assert_eq!(
            codes("module a\n\n// Not about anything.\n\nfn f() -> Unit {\n    ()\n}\n"),
            ["WARP-E0003"]
        );
    }

    #[test]
    fn a_comment_after_code_is_a_remark_on_the_node_whose_line_it_ends() {
        let function = function(
            "module a\n\nfn f() -> Unit {\n    let x = 1 // the binding\n    x // the value\n}\n",
        );

        match &function.body.statements[0] {
            Statement::Let(binding) => assert_eq!(binding.remark.as_deref(), Some("the binding")),
            other => panic!("{other:?}"),
        }
        assert_eq!(function.body.value_remark.as_deref(), Some("the value"));
    }

    #[test]
    fn a_remark_on_a_line_no_node_owns_is_misplaced() {
        assert_eq!(
            codes(
                "module a\n\nfn f(x: Bool) -> Int {\n    if x { // which branch\n        1\n    } else {\n        2\n    }\n}\n"
            ),
            ["WARP-E0003"]
        );
    }

    #[test]
    fn a_statement_that_does_not_end_its_line_is_unexpected() {
        assert_eq!(
            codes("module a\n\nfn f() -> Unit {\n    let x = 1 let y = 2\n}\n"),
            ["WARP-E0019"]
        );
    }

    #[test]
    fn a_block_that_never_closes_is_reported() {
        assert_eq!(
            codes("module a\n\nfn f() -> Unit {\n    let x = 1\n"),
            ["WARP-E0020"]
        );
    }

    #[test]
    fn an_interpolation_that_never_closes_is_reported() {
        assert_eq!(
            codes("module a\n\nfn f() -> String {\n    \"a {b\"\n}\n"),
            ["WARP-E0020"]
        );
    }

    #[test]
    fn precedence_follows_the_table() {
        let function =
            function("module a\n\nfn f() -> Bool {\n    a & b == c || d + e * f < g\n}\n");

        let Some(Expr::Or(left, right)) = function.body.value.as_deref() else {
            panic!("{:?}", function.body.value);
        };
        assert!(matches!(
            **left,
            Expr::Binary {
                op: BinaryOp::BitAnd,
                ..
            }
        ));
        assert!(matches!(
            **right,
            Expr::Binary {
                op: BinaryOp::Lt,
                ..
            }
        ));
        assert!(matches!(
            **right,
            Expr::Binary {
                op: BinaryOp::Lt,
                ..
            }
        ));
        if let Expr::Binary { left, .. } = &**right {
            assert!(matches!(
                **left,
                Expr::Binary {
                    op: BinaryOp::Add,
                    ..
                }
            ));
        }
    }

    #[test]
    fn the_unary_forms_and_a_cast_parse() {
        let function =
            function("module a\n\nfn f(p: &mut Int) -> Int {\n    -(*p as Int) + !0\n}\n");

        assert!(function.body.value.is_some());
        let Some(Expr::Binary { left, .. }) = function.body.value.as_deref() else {
            panic!("{:?}", function.body.value);
        };
        let Expr::Neg(inner) = &**left else {
            panic!("{left:?}");
        };
        assert!(matches!(**inner, Expr::Cast { .. }));
    }

    #[test]
    fn literals_in_every_base_read_as_numbers() {
        let file = clean(
            "module a\n\nconst a: U32 = 0x10\nconst b: U32 = 0o17\nconst c: U32 = 0b1010\nconst d: U32 = 1_000\nconst e: F64 = 1.5e3\n",
        );

        let values: Vec<&Expr> = file
            .items
            .iter()
            .map(|item| match item {
                Item::Const(item) => &item.value,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(values[0], &Expr::Int(16));
        assert_eq!(values[1], &Expr::Int(15));
        assert_eq!(values[2], &Expr::Int(10));
        assert_eq!(values[3], &Expr::Int(1000));
        assert_eq!(values[4].clone(), Expr::Float(Float::of(1500.0)));
    }

    #[test]
    fn a_string_carries_its_text_and_its_interpolations() {
        let function = function(
            "module a\n\nfn f(name: &String) -> String {\n    \"hi {name}, {{literal}} \\u{41}\"\n}\n",
        );

        let Some(Expr::String(parts)) = function.body.value.as_deref() else {
            panic!("{:?}", function.body.value);
        };
        assert_eq!(parts[0], StringPart::Text("hi ".to_owned()));
        assert_eq!(parts[1], StringPart::Expr(Expr::Name("name".to_owned())));
        assert_eq!(parts[2], StringPart::Text(", {literal} A".to_owned()));
    }

    #[test]
    fn calls_indexes_fields_and_paths_are_postfix() {
        let function = function(
            "module a\n\nfn f(l: &List<Int>) -> Int {\n    std::read_u32(l, 0) + l.0 + l[1]\n}\n",
        );

        assert!(matches!(
            function.body.value.as_deref(),
            Some(Expr::Binary { .. })
        ));
    }

    #[test]
    fn a_turbofish_carries_its_type_arguments() {
        let function = function("module a\n\nfn f() -> Int {\n    first::<Int>(l)\n}\n");

        let Some(Expr::Call { type_args, .. }) = function.body.value.as_deref() else {
            panic!("{:?}", function.body.value);
        };
        assert_eq!(type_args, &[Ty::Prim(Prim::Int)]);
    }

    #[test]
    fn control_flow_parses() {
        let function = function(
            "module a\n\nfn f(n: Int) -> Int {\n    let mut total = 0\n    for i in l {\n        total = total + i\n    }\n    while total > 0 {\n        total = total - 1\n        if total == 3 {\n            continue\n        }\n    }\n    match n {\n        0 => 1\n        _ => 2\n    }\n}\n",
        );

        assert_eq!(function.body.statements.len(), 3);
        assert!(matches!(
            &function.body.value,
            Some(value) if matches!(**value, Expr::Match { .. })
        ));
    }

    #[test]
    fn literals_structs_and_errors_are_expressions() {
        let function = function(
            "module a\n\nfn f() -> Int | BadMagic {\n    return error BadMagic { got: 0 }\n}\n",
        );

        let Some(Statement::Return {
            value: Some(Expr::ErrorLit { name, fields }),
            ..
        }) = function.body.statements.first()
        else {
            panic!("{:?}", function.body.statements);
        };
        assert_eq!(name, "BadMagic");
        assert_eq!(fields.len(), 1);
    }

    #[test]
    fn a_struct_literal_is_an_expression() {
        let function = function("module a\n\nfn f() -> Point {\n    Point { x: 1, y: 2 }\n}\n");

        let Some(Expr::StructLit { name, fields }) = function.body.value.as_deref() else {
            panic!("{:?}", function.body.value);
        };
        assert_eq!(name, "Point");
        assert_eq!(fields.len(), 2);
    }

    #[test]
    fn patterns_bind_literals_variants_and_tuples() {
        let function = function(
            "module a\n\nfn f() -> Int {\n    match p {\n        _ => 0\n        (a, b) => 1\n        BadMagic { got } => 2\n        ShortBuffer => 3\n    }\n}\n",
        );

        let Some(Expr::Match { arms, .. }) = function.body.value.as_deref() else {
            panic!("{:?}", function.body.value);
        };
        assert_eq!(arms[0].pattern, Pattern::Wild);
        assert!(matches!(arms[1].pattern, Pattern::Tuple(_)));
        assert!(matches!(
            &arms[2].pattern,
            Pattern::Variant { fields: Some(fields), .. } if fields.len() == 1
        ));
        assert_eq!(
            arms[3].pattern,
            Pattern::Variant {
                path: vec!["ShortBuffer".to_owned()],
                fields: None
            }
        );
    }

    #[test]
    fn a_pattern_names_a_case_by_the_path_that_declares_it() {
        let function = function(
            "module a\n\nfn f() -> Int {\n    match p {\n        std::IoError => 0\n        a::b::Missing => 1\n        Empty {\n            got,\n        } => 2\n    }\n}\n",
        );

        let Some(Expr::Match { arms, .. }) = function.body.value.as_deref() else {
            panic!("{:?}", function.body.value);
        };
        assert_eq!(
            arms[0].pattern,
            Pattern::Variant {
                path: vec!["std".to_owned(), "IoError".to_owned()],
                fields: None
            }
        );
        assert_eq!(
            arms[1].pattern,
            Pattern::Variant {
                path: vec!["a".to_owned(), "b".to_owned(), "Missing".to_owned()],
                fields: None
            }
        );
        assert!(matches!(
            &arms[2].pattern,
            Pattern::Variant { path, fields: Some(fields) }
                if path == &["Empty".to_owned()] && fields.len() == 1
        ));
    }

    #[test]
    fn try_applies_to_the_whole_expression_to_its_right() {
        let function = function(
            "module a

fn f() -> Int {
    try g() + 1
}
",
        );

        let Some(Expr::Try(inner)) = function.body.value.as_deref() else {
            panic!("{:?}", function.body.value);
        };
        assert!(matches!(
            **inner,
            Expr::Binary {
                op: BinaryOp::Add,
                ..
            }
        ));
    }

    #[test]
    fn truncating_at_every_token_boundary_never_panics() {
        let sources = [
            "module a::b\n\nfn f<'a, T>(x: &'a List<T>) -> Int effect {io} requires x.len > 0 {\n    let y = try std::read(&x[0])\n    if y != 0 {\n        return -y as Int\n    }\n    match y {\n        0 => 1\n        _ => 2\n    }\n}\n\nexample \"works\" {\n    std::assert(f(&l) == 1)\n}\n",
            "module a\n\ntype Shape {\n    Dot {\n        at: Point\n    }\n}\n\nerror E {\n    got: U32\n}\n\nconst c: Int = 0x1F\n\nskill s for [c] {\n    \"Prose.\"\n}\n",
        ];

        for source in sources {
            let (tokens, _) = lexer::lex("a.warp", source);
            for length in 0..=tokens.len() {
                let _ = parse("a.warp", source, &tokens[..length]);
            }
        }
    }
}
