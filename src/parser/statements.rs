//! §4: blocks and statements. A newline ends a statement (R3), so one
//! statement is one line; the last expression of a block, when it is not a
//! statement, is the block's value.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::Parser;
use crate::lexer::Kind;
use crate::tree::{Block, Let, Statement};

impl<'a> Parser<'a> {
    /// A block, and the remark at the end of the line its opening brace sits
    /// on, which belongs to whoever owns that `{` (the item, or the statement
    /// holding a block expression).
    pub(super) fn block(&mut self) -> Option<(Block, Option<String>)> {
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
}
