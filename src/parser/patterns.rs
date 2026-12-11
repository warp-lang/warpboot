//! §6: patterns — the wildcard, a binding, a literal, a tuple, and a case
//! named by the path that declares it.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::Parser;
use super::literals::{float, integer};
use super::strings::unescape;
use crate::lexer::Kind;
use crate::tree::{Lit, Pattern};

impl<'a> Parser<'a> {
    pub(super) fn pattern(&mut self) -> Pattern {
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
}
