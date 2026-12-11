//! §5: expressions. The precedence chain runs from `expression` down to
//! `primary`, one function per row of the grammar's table.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::Parser;
use super::literals::{float, integer};
use crate::lexer::Kind;
use crate::tree::{Arm, BinaryOp, Block, Expr};

impl<'a> Parser<'a> {
    pub(super) fn expression(&mut self) -> Expr {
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
}
