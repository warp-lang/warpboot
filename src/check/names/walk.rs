//! Walking one item's tree for every path it writes ([grammar.md] §7).
//!
//! A path is a path wherever it sits — a type's `named` node, an expression's
//! `path`, a pattern's variant — so one walk visits all three and asks the
//! [table](super::Table) what each names.
//!
//! **A name bound anywhere in the item is not resolved.** §4's scoping is the
//! calls check's business and this slice does not repeat it: a name that some
//! `let`, parameter, `for` pattern, or `match` arm binds is taken to be a binding
//! even where its scope has ended. That is deliberately conservative — a stale
//! name is not an unknown one, and a check that reported every scoping mistake in
//! the corpus as an unresolved name would bury the finding it exists for. What is
//! left is genuinely unknown: a name no item, `std` primitive, type parameter, or
//! binding anywhere in the item accounts for.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use std::collections::BTreeSet;

use crate::diagnostic::Diagnostic;
use crate::package::Assigned;
use crate::printer::{self, Printed, Step};
use crate::tree::{Arm, Block, Expr, Item, Pattern, Statement, StringPart, Ty, TypeParam};

use super::{Resolution, Table, private, unresolved};

/// Every diagnostic the item has for the names it writes.
pub(super) fn item(table: &Table, module: &[String], assigned: &Assigned) -> Vec<Diagnostic> {
    let printed = printer::item_with_spans(&assigned.item);
    let mut walk = Walk {
        table,
        module,
        id: &assigned.id,
        printed: &printed,
        item: &assigned.item,
        bound: bindings(&assigned.item),
        diagnostics: Vec::new(),
    };

    walk.item();
    walk.diagnostics
}

struct Walk<'a> {
    table: &'a Table,
    module: &'a [String],
    id: &'a str,
    printed: &'a Printed,
    item: &'a Item,
    bound: BTreeSet<String>,
    diagnostics: Vec<Diagnostic>,
}

impl Walk<'_> {
    fn item(&mut self) {
        match self.item {
            Item::Fn(item) => {
                self.params(&item.params);
                self.ty(&item.returns, &[Step::field("returns")]);
                if let Some(requires) = &item.requires {
                    self.expr(requires, &[Step::field("requires")]);
                }
                if let Some(ensures) = &item.ensures {
                    self.expr(ensures, &[Step::field("ensures")]);
                }
                self.block(&item.body, &[Step::field("body")]);
                for (at, example) in item.examples.iter().enumerate() {
                    self.block(
                        &example.body,
                        &[
                            Step::field("examples"),
                            Step::index(at),
                            Step::field("body"),
                        ],
                    );
                }
            }
            Item::Primitive(item) => {
                self.params(&item.params);
                self.ty(&item.returns, &[Step::field("returns")]);
            }
            Item::Type(item) => {
                self.fields(&item.fields, &[Step::field("fields")]);
                for (at, variant) in item.variants.iter().enumerate() {
                    self.fields(
                        &variant.fields,
                        &[
                            Step::field("variants"),
                            Step::index(at),
                            Step::field("fields"),
                        ],
                    );
                }
            }
            Item::Error(item) => self.fields(&item.fields, &[Step::field("fields")]),
            Item::Const(item) => {
                self.ty(&item.ty, &[Step::field("ty")]);
                self.expr(&item.value, &[Step::field("value")]);
            }
            Item::Instruction(_) | Item::Skill(_) => {}
        }
    }

    fn params(&mut self, params: &[crate::tree::Param]) {
        for (at, param) in params.iter().enumerate() {
            self.ty(
                &param.ty,
                &[Step::field("params"), Step::index(at), Step::field("ty")],
            );
        }
    }

    fn fields(&mut self, fields: &[crate::tree::Field], at: &[Step]) {
        for (index, field) in fields.iter().enumerate() {
            let mut path = at.to_vec();
            path.push(Step::index(index));
            path.push(Step::field("ty"));
            self.ty(&field.ty, &path);
        }
    }

    fn ty(&mut self, value: &Ty, at: &[Step]) {
        match value {
            Ty::Named { path, args } => {
                if !(path.len() == 1 && self.is_param(&path[0])) {
                    self.named(path, at);
                }
                for (index, arg) in args.iter().enumerate() {
                    let mut below = at.to_vec();
                    below.push(Step::field("args"));
                    below.push(Step::index(index));
                    self.ty(arg, &below);
                }
            }
            Ty::Ref { ty, .. } | Ty::RefMut { ty, .. } => {
                let mut below = at.to_vec();
                below.push(Step::field("ty"));
                self.ty(ty, &below);
            }
            Ty::Tuple(items) => {
                for (index, item) in items.iter().enumerate() {
                    let mut below = at.to_vec();
                    below.push(Step::field("items"));
                    below.push(Step::index(index));
                    self.ty(item, &below);
                }
            }
            Ty::Fn { params, returns } => {
                for (index, param) in params.iter().enumerate() {
                    let mut below = at.to_vec();
                    below.push(Step::field("params"));
                    below.push(Step::index(index));
                    self.ty(param, &below);
                }
                let mut below = at.to_vec();
                below.push(Step::field("returns"));
                self.ty(returns, &below);
            }
            Ty::Union(arms) => {
                for (index, arm) in arms.iter().enumerate() {
                    let mut below = at.to_vec();
                    below.push(Step::field("arms"));
                    below.push(Step::index(index));
                    self.ty(arm, &below);
                }
            }
            Ty::Prim(_) | Ty::Unit => {}
        }
    }

    fn block(&mut self, block: &Block, at: &[Step]) {
        for (index, statement) in block.statements.iter().enumerate() {
            let mut below = at.to_vec();
            below.push(Step::field("statements"));
            below.push(Step::index(index));
            self.statement(statement, &below);
        }

        if let Some(value) = &block.value {
            let mut below = at.to_vec();
            below.push(Step::field("value"));
            self.expr(value, &below);
        }
    }

    fn statement(&mut self, statement: &Statement, at: &[Step]) {
        match statement {
            Statement::Let(binding) => {
                if let Some(ty) = &binding.ty {
                    let mut below = at.to_vec();
                    below.push(Step::field("ty"));
                    self.ty(ty, &below);
                }
                let mut below = at.to_vec();
                below.push(Step::field("value"));
                self.expr(&binding.value, &below);
            }
            Statement::Assign { target, value, .. } => {
                for (field, expr) in [("target", target), ("value", value)] {
                    let mut below = at.to_vec();
                    below.push(Step::field(field));
                    self.expr(expr, &below);
                }
            }
            Statement::Expr { value, .. } => {
                let mut below = at.to_vec();
                below.push(Step::field("value"));
                self.expr(value, &below);
            }
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    let mut below = at.to_vec();
                    below.push(Step::field("value"));
                    self.expr(value, &below);
                }
            }
            Statement::Break { .. } | Statement::Continue { .. } => {}
        }
    }

    fn expr(&mut self, value: &Expr, at: &[Step]) {
        let below = |field: &'static str| {
            let mut path = at.to_vec();
            path.push(Step::field(field));
            path
        };

        match value {
            Expr::Name(name) => self.name(std::slice::from_ref(name), at),
            Expr::Path(segments) => self.name(segments, at),
            Expr::String(parts) => {
                for (index, part) in parts.iter().enumerate() {
                    if let StringPart::Expr(inner) = part {
                        let mut path = at.to_vec();
                        path.push(Step::field("parts"));
                        path.push(Step::index(index));
                        path.push(Step::field("expr"));
                        self.expr(inner, &path);
                    }
                }
            }
            Expr::Call {
                callee,
                type_args,
                args,
            } => {
                self.expr(callee, &below("callee"));
                for (index, arg) in type_args.iter().enumerate() {
                    let mut path = below("type_args");
                    path.push(Step::index(index));
                    self.ty(arg, &path);
                }
                for (index, arg) in args.iter().enumerate() {
                    let mut path = below("args");
                    path.push(Step::index(index));
                    self.expr(arg, &path);
                }
            }
            Expr::Index { base, index } => {
                self.expr(base, &below("base"));
                self.expr(index, &below("index"));
            }
            Expr::Field { base, .. } | Expr::TupleIndex { base, .. } => {
                self.expr(base, &below("base"));
            }
            Expr::Try(inner)
            | Expr::Not(inner)
            | Expr::Neg(inner)
            | Expr::Borrow(inner)
            | Expr::BorrowMut(inner)
            | Expr::Deref(inner) => self.expr(inner, &below("value")),
            Expr::And(left, right) | Expr::Or(left, right) => {
                self.expr(left, &below("left"));
                self.expr(right, &below("right"));
            }
            Expr::Binary { left, right, .. } => {
                self.expr(left, &below("left"));
                self.expr(right, &below("right"));
            }
            Expr::Cast { value, ty } => {
                self.expr(value, &below("value"));
                self.ty(ty, &below("ty"));
            }
            Expr::Block(block) => self.block(block, &below("block")),
            Expr::If {
                condition,
                then,
                otherwise,
            } => {
                self.expr(condition, &below("condition"));
                self.block(then, &below("then"));
                if let Some(otherwise) = otherwise {
                    self.expr(otherwise, &below("otherwise"));
                }
            }
            Expr::While { condition, body } => {
                self.expr(condition, &below("condition"));
                self.block(body, &below("body"));
            }
            Expr::For {
                pattern,
                iterable,
                body,
            } => {
                self.pattern(pattern, &below("pattern"));
                self.expr(iterable, &below("iterable"));
                self.block(body, &below("body"));
            }
            Expr::Match { scrutinee, arms } => {
                self.expr(scrutinee, &below("scrutinee"));
                for (index, arm) in arms.iter().enumerate() {
                    let mut path = below("arms");
                    path.push(Step::index(index));
                    self.arm(arm, &path);
                }
            }
            Expr::StructLit { fields, .. } | Expr::ErrorLit { fields, .. } => {
                for (index, (_, field)) in fields.iter().enumerate() {
                    let mut path = below("fields");
                    path.push(Step::index(index));
                    path.push(Step::field("value"));
                    self.expr(field, &path);
                }
            }
            Expr::Tuple(items) => {
                for (index, item) in items.iter().enumerate() {
                    let mut path = below("items");
                    path.push(Step::index(index));
                    self.expr(item, &path);
                }
            }
            Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Unit => {}
        }
    }

    fn arm(&mut self, arm: &Arm, at: &[Step]) {
        let mut pattern = at.to_vec();
        pattern.push(Step::field("pattern"));
        self.pattern(&arm.pattern, &pattern);

        let mut value = at.to_vec();
        value.push(Step::field("value"));
        self.expr(&arm.value, &value);
    }

    fn pattern(&mut self, value: &Pattern, at: &[Step]) {
        match value {
            Pattern::Variant { path, fields } => {
                self.case(path, at);
                if let Some(fields) = fields {
                    for (index, (_, inner)) in fields.iter().enumerate() {
                        if let Some(inner) = inner {
                            let mut path = at.to_vec();
                            path.push(Step::field("fields"));
                            path.push(Step::index(index));
                            path.push(Step::field("pattern"));
                            self.pattern(inner, &path);
                        }
                    }
                }
            }
            Pattern::Tuple(items) => {
                for (index, item) in items.iter().enumerate() {
                    let mut path = at.to_vec();
                    path.push(Step::field("items"));
                    path.push(Step::index(index));
                    self.pattern(item, &path);
                }
            }
            Pattern::Wild | Pattern::Lit(_) | Pattern::Bind(_) => {}
        }
    }

    /// A path in a type, which must name a type: an item, `std`, or a parameter.
    fn named(&mut self, path: &[String], at: &[Step]) {
        if self.bound.contains(&path.join("::")) {
            return;
        }

        match self.table.resolve(self.module, path) {
            Resolution::Item { visible: true, .. } => {}
            Resolution::Item { visible: false, .. } => self.report_private(path, at),
            Resolution::Unknown => self.report_unresolved(path, at),
        }
    }

    /// A path in an expression, which may also be a binding.
    fn name(&mut self, path: &[String], at: &[Step]) {
        if path.len() == 1 && self.bound.contains(&path[0]) {
            return;
        }

        match self.table.resolve(self.module, path) {
            Resolution::Item { visible: true, .. } => {}
            Resolution::Item { visible: false, .. } => self.report_private(path, at),
            Resolution::Unknown => self.report_unresolved(path, at),
        }
    }

    /// A pattern's name, which names an item or a variant.
    fn case(&mut self, path: &[String], at: &[Step]) {
        match self.table.resolve_case(self.module, path) {
            Resolution::Item { visible: true, .. } => {}
            Resolution::Item { visible: false, .. } => self.report_private(path, at),
            Resolution::Unknown => self.report_unresolved(path, at),
        }
    }

    fn report_unresolved(&mut self, path: &[String], at: &[Step]) {
        if let Some(range) = self.printed.span(at) {
            self.diagnostics.push(unresolved(self.id, range, path));
        }
    }

    fn report_private(&mut self, path: &[String], at: &[Step]) {
        let Some(range) = self.printed.span(at) else {
            return;
        };

        let target = self.table.target(self.module, path);
        self.diagnostics.push(private(self.id, range, path, target));
    }
}

/// Whether a name is one of the item's type parameters ([types.md] §5).
impl Walk<'_> {
    fn is_param(&self, name: &str) -> bool {
        match self.item {
            Item::Fn(item) => names(&item.type_params).any(|param| param == name),
            Item::Primitive(item) => names(&item.type_params).any(|param| param == name),
            Item::Type(item) => names(&item.type_params).any(|param| param == name),
            _ => false,
        }
    }
}

/// Every name the item binds anywhere in it.
///
/// Scoping is not this slice's question, so a name bound anywhere counts
/// everywhere in the item: a `let` in one arm makes its name known in another.
/// That is what keeps an unresolved-name report to names nothing accounts for.
fn bindings(item: &Item) -> BTreeSet<String> {
    let mut bound = BTreeSet::new();

    match item {
        Item::Fn(item) => {
            for param in &item.params {
                bound.insert(param.name.clone());
            }
            bound.extend(names(&item.type_params).map(str::to_owned));
            collect_block(&item.body, &mut bound);
            for example in &item.examples {
                collect_block(&example.body, &mut bound);
            }
        }
        Item::Primitive(item) => {
            for param in &item.params {
                bound.insert(param.name.clone());
            }
            bound.extend(names(&item.type_params).map(str::to_owned));
        }
        Item::Type(item) => bound.extend(names(&item.type_params).map(str::to_owned)),
        Item::Instruction(_) | Item::Skill(_) | Item::Error(_) | Item::Const(_) => {}
    }

    bound
}

/// The name each type parameter is written with.
fn names(params: &[TypeParam]) -> impl Iterator<Item = &str> {
    params.iter().map(|param| match param {
        TypeParam::Lifetime(name) | TypeParam::Type(name) => name.as_str(),
    })
}

fn collect_block(block: &Block, bound: &mut BTreeSet<String>) {
    for statement in &block.statements {
        match statement {
            Statement::Let(binding) => {
                bound.insert(binding.name.clone());
                collect_expr(&binding.value, bound);
            }
            Statement::Assign { target, value, .. } => {
                collect_expr(target, bound);
                collect_expr(value, bound);
            }
            Statement::Expr { value, .. } => collect_expr(value, bound),
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    collect_expr(value, bound);
                }
            }
            Statement::Break { .. } | Statement::Continue { .. } => {}
        }
    }

    if let Some(value) = &block.value {
        collect_expr(value, bound);
    }
}

fn collect_expr(value: &Expr, bound: &mut BTreeSet<String>) {
    match value {
        Expr::Call { callee, args, .. } => {
            collect_expr(callee, bound);
            for arg in args {
                collect_expr(arg, bound);
            }
        }
        Expr::Index { base, index } => {
            collect_expr(base, bound);
            collect_expr(index, bound);
        }
        Expr::Field { base, .. } | Expr::TupleIndex { base, .. } => collect_expr(base, bound),
        Expr::Try(inner)
        | Expr::Not(inner)
        | Expr::Neg(inner)
        | Expr::Borrow(inner)
        | Expr::BorrowMut(inner)
        | Expr::Deref(inner) => collect_expr(inner, bound),
        Expr::And(left, right) | Expr::Or(left, right) | Expr::Binary { left, right, .. } => {
            collect_expr(left, bound);
            collect_expr(right, bound);
        }
        Expr::Cast { value, .. } => collect_expr(value, bound),
        Expr::Block(block) => collect_block(block, bound),
        Expr::If {
            condition,
            then,
            otherwise,
        } => {
            collect_expr(condition, bound);
            collect_block(then, bound);
            if let Some(otherwise) = otherwise {
                collect_expr(otherwise, bound);
            }
        }
        Expr::While { condition, body } => {
            collect_expr(condition, bound);
            collect_block(body, bound);
        }
        Expr::For {
            pattern,
            iterable,
            body,
        } => {
            collect_pattern(pattern, bound);
            collect_expr(iterable, bound);
            collect_block(body, bound);
        }
        Expr::Match { scrutinee, arms } => {
            collect_expr(scrutinee, bound);
            for arm in arms {
                collect_pattern(&arm.pattern, bound);
                collect_expr(&arm.value, bound);
            }
        }
        Expr::StructLit { fields, .. } | Expr::ErrorLit { fields, .. } => {
            for (_, field) in fields {
                collect_expr(field, bound);
            }
        }
        Expr::Tuple(items) => {
            for item in items {
                collect_expr(item, bound);
            }
        }
        Expr::String(parts) => {
            for part in parts {
                if let StringPart::Expr(inner) = part {
                    collect_expr(inner, bound);
                }
            }
        }
        Expr::Name(_)
        | Expr::Path(_)
        | Expr::Int(_)
        | Expr::Float(_)
        | Expr::Bool(_)
        | Expr::Unit => {}
    }
}

fn collect_pattern(value: &Pattern, bound: &mut BTreeSet<String>) {
    match value {
        Pattern::Bind(name) => {
            bound.insert(name.clone());
        }
        Pattern::Variant { fields, .. } => {
            if let Some(fields) = fields {
                for (name, inner) in fields {
                    // `Circle { radius }` binds `radius`; `Circle { radius: r }`
                    // binds `r` and only names the field.
                    match inner {
                        Some(inner) => collect_pattern(inner, bound),
                        None => {
                            bound.insert(name.clone());
                        }
                    }
                }
            }
        }
        Pattern::Tuple(items) => {
            for item in items {
                collect_pattern(item, bound);
            }
        }
        Pattern::Wild | Pattern::Lit(_) => {}
    }
}
