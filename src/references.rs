//! Which items name which: what a `delete` has to clear before it is accepted.
//!
//! `WARP-E0507 item-still-referenced` fires when another item in the package
//! resolves a reference to the item being deleted — from a body, a signature, an
//! `example`, or an instruction's or a skill's `for` ([contract §4], [decision
//! 0010]). Resolving one is [types.md] §10's rule read narrowly: there is no
//! `use` and no re-export, so a name declared in another module is written by
//! its full path, and a bare name names something in the module it is written in
//! — an item, or a binding in scope. A binding hides an item of its name, which
//! is the one rule this file states that no document does (filed as warp#142).
//!
//! This is the reference question only. It is not name resolution: nothing here
//! reports an unresolved name, and a name that resolves to no item is not a
//! reference to one.
//!
//! [contract §4]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [decision 0010]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0010-a-rename-and-a-deletion-are-edits-of-their-own.md
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md

use crate::tree::{Arm, Block, Expr, Item, Pattern, Statement, Ty};

/// One reference, as it is spelled in the item that makes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    /// The ID of the item named.
    pub item: String,
    /// The text that spells it — `parse_header`, or `lexer::scan`.
    pub spelled: String,
}

/// One module's items, by the names that resolve to them.
pub struct Names<'a> {
    modules: Vec<(&'a str, Vec<(&'a str, &'a Item)>)>,
}

impl<'a> Names<'a> {
    /// The names every module of a package gives it.
    pub fn new(modules: &'a [(String, Vec<(String, Item)>)]) -> Self {
        Self {
            modules: modules
                .iter()
                .map(|(path, items)| {
                    (
                        path.as_str(),
                        items.iter().map(|(id, item)| (id.as_str(), item)).collect(),
                    )
                })
                .collect(),
        }
    }

    /// Every item `item` names, in source order, without duplicates.
    pub fn of(&self, module: &str, item: &Item) -> Vec<Reference> {
        let mut found = Vec::new();
        let mut bindings = Vec::new();

        match item {
            Item::Fn(item) => {
                for param in &item.params {
                    self.ty(module, &param.ty, &mut found);
                }
                self.ty(module, &item.returns, &mut found);

                // The parameters are in scope in the contracts and the body
                // ([model.md] §10), and `result` only in `ensures`.
                let mut params: Vec<String> =
                    item.params.iter().map(|param| param.name.clone()).collect();
                let mut scope = vec![params.clone()];
                if let Some(requires) = &item.requires {
                    self.expr(module, requires, &mut scope, &mut found);
                }
                if let Some(ensures) = &item.ensures {
                    params.push("result".to_owned());
                    scope[0].push("result".to_owned());
                    self.expr(module, ensures, &mut scope, &mut found);
                }
                bindings.push(params);
                self.block(module, &item.body, &mut bindings, &mut found);
            }
            Item::Primitive(item) => {
                for param in &item.params {
                    self.ty(module, &param.ty, &mut found);
                }
                self.ty(module, &item.returns, &mut found);
            }
            Item::Const(item) => {
                self.ty(module, &item.ty, &mut found);
                self.expr(module, &item.value, &mut bindings, &mut found);
            }
            Item::Type(item) => {
                for field in &item.fields {
                    self.ty(module, &field.ty, &mut found);
                }
                for variant in &item.variants {
                    for field in &variant.fields {
                        self.ty(module, &field.ty, &mut found);
                    }
                }
            }
            Item::Error(item) => {
                for field in &item.fields {
                    self.ty(module, &field.ty, &mut found);
                }
            }
            Item::Instruction(item) => {
                for name in &item.items {
                    self.name(module, name, Naming::Any, &[], &mut found);
                }
            }
            Item::Skill(item) => {
                for name in &item.items {
                    self.name(module, name, Naming::Any, &[], &mut found);
                }
            }
        }

        for example in item.examples() {
            let mut bindings = Vec::new();
            self.block(module, &example.body, &mut bindings, &mut found);
        }

        found
    }

    /// Resolves `path` in `module` to the item it names, if it names one.
    fn resolve(&self, module: &str, path: &[String], naming: Naming) -> Option<&'a str> {
        let (name, rest) = path.split_last()?;
        let module_path = rest.join("::");
        let module = if rest.is_empty() {
            module
        } else {
            module_path.as_str()
        };

        let (_, items) = self.modules.iter().find(|(path, _)| *path == module)?;
        items
            .iter()
            .find(|(_, item)| item.name() == name && naming.accepts(item))
            .map(|(id, _)| *id)
    }

    /// Adds the item `path` names, if it names one.
    fn add(&self, module: &str, path: &[String], naming: Naming, found: &mut Vec<Reference>) {
        if let Some(id) = self.resolve(module, path, naming) {
            let spelled = path.join("::");
            if !found
                .iter()
                .any(|reference| reference.item == id && reference.spelled == spelled)
            {
                found.push(Reference {
                    item: id.to_owned(),
                    spelled,
                });
            }
        }
    }

    /// Adds the item the bare `name` names, unless a binding holds it.
    fn name(
        &self,
        module: &str,
        name: &str,
        naming: Naming,
        bindings: &[Vec<String>],
        found: &mut Vec<Reference>,
    ) {
        if bindings
            .iter()
            .any(|scope| scope.iter().any(|bound| bound == name))
        {
            return;
        }
        self.add(module, &[name.to_owned()], naming, found);
    }

    fn ty(&self, module: &str, value: &Ty, found: &mut Vec<Reference>) {
        match value {
            Ty::Named { path, args } => {
                self.add(module, path, Naming::Type, found);
                for arg in args {
                    self.ty(module, arg, found);
                }
            }
            Ty::Ref { ty, .. } | Ty::RefMut { ty, .. } => self.ty(module, ty, found),
            Ty::Tuple(items) | Ty::Union(items) => {
                for item in items {
                    self.ty(module, item, found);
                }
            }
            Ty::Fn { params, returns } => {
                for param in params {
                    self.ty(module, param, found);
                }
                self.ty(module, returns, found);
            }
            Ty::Prim(_) | Ty::Unit => {}
        }
    }

    fn block(
        &self,
        module: &str,
        block: &Block,
        bindings: &mut Vec<Vec<String>>,
        found: &mut Vec<Reference>,
    ) {
        bindings.push(Vec::new());
        for statement in &block.statements {
            match statement {
                Statement::Let(binding) => {
                    if let Some(ty) = &binding.ty {
                        self.ty(module, ty, found);
                    }
                    self.expr(module, &binding.value, bindings, found);
                    bindings
                        .last_mut()
                        .expect("a block has a scope")
                        .push(binding.name.clone());
                }
                Statement::Assign { target, value, .. } => {
                    self.expr(module, target, bindings, found);
                    self.expr(module, value, bindings, found);
                }
                Statement::Expr { value, .. } => self.expr(module, value, bindings, found),
                Statement::Return {
                    value: Some(value), ..
                } => {
                    self.expr(module, value, bindings, found);
                }
                Statement::Return { value: None, .. }
                | Statement::Break { .. }
                | Statement::Continue { .. } => {}
            }
        }
        if let Some(value) = &block.value {
            self.expr(module, value, bindings, found);
        }
        bindings.pop();
    }

    fn expr(
        &self,
        module: &str,
        value: &Expr,
        bindings: &mut Vec<Vec<String>>,
        found: &mut Vec<Reference>,
    ) {
        match value {
            Expr::Name(name) => self.name(module, name, Naming::Value, bindings, found),
            Expr::Path(path) => self.add(module, path, Naming::Value, found),
            Expr::Call {
                callee,
                type_args,
                args,
            } => {
                self.expr(module, callee, bindings, found);
                for arg in type_args {
                    self.ty(module, arg, found);
                }
                for arg in args {
                    self.expr(module, arg, bindings, found);
                }
            }
            Expr::Index { base, index } => {
                self.expr(module, base, bindings, found);
                self.expr(module, index, bindings, found);
            }
            Expr::Field { base, .. } | Expr::TupleIndex { base, .. } => {
                self.expr(module, base, bindings, found);
            }
            Expr::Try(inner)
            | Expr::Not(inner)
            | Expr::Neg(inner)
            | Expr::Borrow(inner)
            | Expr::BorrowMut(inner)
            | Expr::Deref(inner) => self.expr(module, inner, bindings, found),
            Expr::And(left, right) | Expr::Or(left, right) => {
                self.expr(module, left, bindings, found);
                self.expr(module, right, bindings, found);
            }
            Expr::Binary { left, right, .. } => {
                self.expr(module, left, bindings, found);
                self.expr(module, right, bindings, found);
            }
            Expr::Cast { value, ty } => {
                self.expr(module, value, bindings, found);
                self.ty(module, ty, found);
            }
            Expr::Block(block) => self.block(module, block, bindings, found),
            Expr::If {
                condition,
                then,
                otherwise,
            } => {
                self.expr(module, condition, bindings, found);
                self.block(module, then, bindings, found);
                if let Some(otherwise) = otherwise {
                    self.expr(module, otherwise, bindings, found);
                }
            }
            Expr::While { condition, body } => {
                self.expr(module, condition, bindings, found);
                self.block(module, body, bindings, found);
            }
            Expr::For {
                pattern,
                iterable,
                body,
            } => {
                self.expr(module, iterable, bindings, found);
                bindings.push(Vec::new());
                self.pattern(module, pattern, bindings, found);
                self.block(module, body, bindings, found);
                bindings.pop();
            }
            Expr::Match { scrutinee, arms } => {
                self.expr(module, scrutinee, bindings, found);
                for arm in arms {
                    self.arm(module, arm, bindings, found);
                }
            }
            Expr::StructLit { name, fields } => {
                self.name(module, name, Naming::Type, bindings, found);
                for (_, value) in fields {
                    self.expr(module, value, bindings, found);
                }
            }
            Expr::ErrorLit { name, fields } => {
                self.name(module, name, Naming::Case, bindings, found);
                for (_, value) in fields {
                    self.expr(module, value, bindings, found);
                }
            }
            Expr::String(parts) => {
                for part in parts {
                    if let crate::tree::StringPart::Expr(inner) = part {
                        self.expr(module, inner, bindings, found);
                    }
                }
            }
            Expr::Tuple(items) => {
                for item in items {
                    self.expr(module, item, bindings, found);
                }
            }
            Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Unit => {}
        }
    }

    fn arm(
        &self,
        module: &str,
        arm: &Arm,
        bindings: &mut Vec<Vec<String>>,
        found: &mut Vec<Reference>,
    ) {
        bindings.push(Vec::new());
        self.pattern(module, &arm.pattern, bindings, found);
        self.expr(module, &arm.value, bindings, found);
        bindings.pop();
    }

    fn pattern(
        &self,
        module: &str,
        pattern: &Pattern,
        bindings: &mut Vec<Vec<String>>,
        found: &mut Vec<Reference>,
    ) {
        match pattern {
            Pattern::Bind(name) => bindings
                .last_mut()
                .expect("a pattern is in a scope")
                .push(name.clone()),
            Pattern::Variant { path, fields } => {
                self.add(module, path, Naming::Case, found);
                if let Some(fields) = fields {
                    for (name, pattern) in fields {
                        match pattern {
                            Some(pattern) => self.pattern(module, pattern, bindings, found),
                            None => bindings
                                .last_mut()
                                .expect("a pattern is in a scope")
                                .push(name.clone()),
                        }
                    }
                }
            }
            Pattern::Tuple(items) => {
                for item in items {
                    self.pattern(module, item, bindings, found);
                }
            }
            Pattern::Wild | Pattern::Lit(_) => {}
        }
    }
}

/// What a position can name, so that a name in a type is not read as a reference
/// to the function of the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Naming {
    /// A name in an expression: a function, a primitive, or a constant.
    Value,
    /// A name in a type: a declared type or an error case.
    Type,
    /// A name in a pattern or a literal: a declared type or an error case.
    Case,
    /// A name in an instruction's or a skill's `for`: any item.
    Any,
}

impl Naming {
    /// Whether an item of this kind can be named in this position.
    fn accepts(self, item: &Item) -> bool {
        match self {
            Naming::Value => {
                matches!(item, Item::Fn(_) | Item::Primitive(_) | Item::Const(_))
            }
            Naming::Type | Naming::Case => matches!(item, Item::Type(_) | Item::Error(_)),
            Naming::Any => !matches!(item, Item::Instruction(_) | Item::Skill(_)),
        }
    }
}
