//! §3: the type grammar — `ty`, `atom_ty`, a type's arguments, and the
//! lists of typed names a declaration writes: a type's fields, a
//! signature's parameters, and its type parameters.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::Parser;
use crate::lexer::Kind;
use crate::tree::{Field, Param, Prim, Ty, TypeParam};

impl<'a> Parser<'a> {
    pub(super) fn ty(&mut self) -> Ty {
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

    pub(super) fn atom_ty(&mut self) -> Ty {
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

    pub(super) fn fields(&mut self, close: &str) -> Option<Vec<Field>> {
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

    pub(super) fn params(&mut self) -> Option<Vec<Param>> {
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

    pub(super) fn type_params(&mut self) -> Vec<TypeParam> {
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
}
