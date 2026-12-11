//! §2: files and items — the module declaration, the dispatch on an item's
//! keyword, and every item form: `fn`, `primitive fn`, `type`, `error`,
//! `const`, `instruction`, `skill`, and `example`.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::Parser;
use super::strings::unescape;
use crate::lexer::{Kind, Token};
use crate::tree::{
    Const, Effect, ErrorItem, Example, Expr, Field, File, Fn, Instruction, Item, Primitive, Skill,
    TypeItem, Variant,
};

impl<'a> Parser<'a> {
    pub(super) fn file(&mut self) -> File {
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
