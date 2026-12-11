//! The canonical serialization of the tree ([grammar.md] §7).
//!
//! `identity.md` hashes exactly these bytes, so two implementations that agree
//! on a tree must agree here character for character: UTF-8, no whitespace, keys
//! in the order §7's table lists them, arrays in source order, integers as JSON
//! numbers, and strings with `"` and `\` escaped and every control character as
//! `\u00XX`.
//!
//! Nothing else is in the object — no name IDs, no hashes, no source offsets —
//! which is what makes a digest a function of the program rather than of where
//! it was saved.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use crate::tree::{
    Arm, Block, Effect, Expr, Field, File, Float, Item, Lit, Param, Pattern, Statement, StringPart,
    Ty, TypeParam, Variant,
};

/// The canonical bytes of a file.
pub fn file(value: &File) -> String {
    let mut out = String::from("{\"module\":");
    strings(&mut out, &value.module);
    out.push_str(",\"items\":[");
    for (at, entry) in value.items.iter().enumerate() {
        if at > 0 {
            out.push(',');
        }
        out.push_str(&item(entry));
    }
    out.push_str("]}");
    out
}

/// The canonical bytes of one item, which is what its digest covers.
pub fn item(value: &Item) -> String {
    match value {
        Item::Fn(item) => {
            let mut out = String::from("{\"kind\":\"fn\",\"public\":");
            boolean(&mut out, item.public);
            out.push_str(",\"name\":");
            string(&mut out, &item.name);
            out.push_str(",\"type_params\":");
            list(&mut out, &item.type_params, type_param);
            out.push_str(",\"params\":");
            list(&mut out, &item.params, param);
            out.push_str(",\"returns\":");
            ty(&mut out, &item.returns);
            out.push_str(",\"effects\":");
            list(&mut out, &item.effects, effect);
            out.push_str(",\"requires\":");
            optional(&mut out, item.requires.as_ref(), expr);
            out.push_str(",\"ensures\":");
            optional(&mut out, item.ensures.as_ref(), expr);
            out.push_str(",\"body\":");
            block(&mut out, &item.body);
            out.push_str(",\"examples\":");
            list(&mut out, &item.examples, example);
            out.push_str(",\"doc\":");
            strings(&mut out, &item.doc);
            out.push_str(",\"remark\":");
            optional(
                &mut out,
                item.remark.as_ref(),
                |out: &mut String, value: &String| string(out, value),
            );
            out.push('}');
            out
        }
        Item::Type(item) => {
            let mut out = String::from("{\"kind\":\"type\",\"public\":");
            boolean(&mut out, item.public);
            out.push_str(",\"name\":");
            string(&mut out, &item.name);
            out.push_str(",\"type_params\":");
            list(&mut out, &item.type_params, type_param);
            out.push_str(",\"fields\":");
            list(&mut out, &item.fields, field);
            out.push_str(",\"variants\":");
            list(&mut out, &item.variants, variant);
            out.push_str(",\"examples\":");
            list(&mut out, &item.examples, example);
            out.push_str(",\"doc\":");
            strings(&mut out, &item.doc);
            out.push_str(",\"remark\":");
            optional(
                &mut out,
                item.remark.as_ref(),
                |out: &mut String, value: &String| string(out, value),
            );
            out.push_str(",\"close_remark\":");
            optional(
                &mut out,
                item.close_remark.as_ref(),
                |out: &mut String, value: &String| string(out, value),
            );
            out.push('}');
            out
        }
        Item::Error(item) => {
            let mut out = String::from("{\"kind\":\"error\",\"public\":");
            boolean(&mut out, item.public);
            out.push_str(",\"name\":");
            string(&mut out, &item.name);
            out.push_str(",\"fields\":");
            list(&mut out, &item.fields, field);
            out.push_str(",\"examples\":");
            list(&mut out, &item.examples, example);
            out.push_str(",\"doc\":");
            strings(&mut out, &item.doc);
            out.push_str(",\"remark\":");
            optional(
                &mut out,
                item.remark.as_ref(),
                |out: &mut String, value: &String| string(out, value),
            );
            out.push_str(",\"close_remark\":");
            optional(
                &mut out,
                item.close_remark.as_ref(),
                |out: &mut String, value: &String| string(out, value),
            );
            out.push('}');
            out
        }
        Item::Const(item) => {
            let mut out = String::from("{\"kind\":\"const\",\"public\":");
            boolean(&mut out, item.public);
            out.push_str(",\"name\":");
            string(&mut out, &item.name);
            out.push_str(",\"ty\":");
            ty(&mut out, &item.ty);
            out.push_str(",\"value\":");
            expr(&mut out, &item.value);
            out.push_str(",\"examples\":");
            list(&mut out, &item.examples, example);
            out.push_str(",\"doc\":");
            strings(&mut out, &item.doc);
            out.push_str(",\"remark\":");
            optional(
                &mut out,
                item.remark.as_ref(),
                |out: &mut String, value: &String| string(out, value),
            );
            out.push('}');
            out
        }
        Item::Primitive(item) => {
            let mut out = String::from("{\"kind\":\"primitive\",\"public\":");
            boolean(&mut out, item.public);
            out.push_str(",\"name\":");
            string(&mut out, &item.name);
            out.push_str(",\"type_params\":");
            list(&mut out, &item.type_params, type_param);
            out.push_str(",\"params\":");
            list(&mut out, &item.params, param);
            out.push_str(",\"returns\":");
            ty(&mut out, &item.returns);
            out.push_str(",\"effects\":");
            list(&mut out, &item.effects, effect);
            out.push_str(",\"examples\":");
            list(&mut out, &item.examples, example);
            out.push_str(",\"doc\":");
            strings(&mut out, &item.doc);
            out.push_str(",\"remark\":");
            optional(
                &mut out,
                item.remark.as_ref(),
                |out: &mut String, value: &String| string(out, value),
            );
            out.push('}');
            out
        }
        Item::Instruction(item) => {
            let mut out = String::from("{\"kind\":\"instruction\",\"name\":");
            string(&mut out, &item.name);
            out.push_str(",\"for\":");
            strings(&mut out, &item.items);
            out.push_str(",\"text\":");
            string(&mut out, &item.text);
            out.push_str(",\"remark\":");
            optional(
                &mut out,
                item.remark.as_ref(),
                |out: &mut String, value: &String| string(out, value),
            );
            out.push_str(",\"close_remark\":");
            optional(
                &mut out,
                item.close_remark.as_ref(),
                |out: &mut String, value: &String| string(out, value),
            );
            out.push('}');
            out
        }
        Item::Skill(item) => {
            let mut out = String::from("{\"kind\":\"skill\",\"name\":");
            string(&mut out, &item.name);
            out.push_str(",\"for\":");
            strings(&mut out, &item.items);
            out.push_str(",\"text\":");
            string(&mut out, &item.text);
            out.push_str(",\"remark\":");
            optional(
                &mut out,
                item.remark.as_ref(),
                |out: &mut String, value: &String| string(out, value),
            );
            out.push_str(",\"close_remark\":");
            optional(
                &mut out,
                item.close_remark.as_ref(),
                |out: &mut String, value: &String| string(out, value),
            );
            out.push('}');
            out
        }
    }
}

fn example(out: &mut String, value: &crate::tree::Example) {
    out.push_str("{\"name\":");
    string(out, &value.name);
    out.push_str(",\"body\":");
    block(out, &value.body);
    out.push_str(",\"remark\":");
    optional(
        out,
        value.remark.as_ref(),
        |out: &mut String, value: &String| string(out, value),
    );
    out.push_str(",\"close_remark\":");
    optional(
        out,
        value.close_remark.as_ref(),
        |out: &mut String, value: &String| string(out, value),
    );
    out.push('}');
}

fn type_param(out: &mut String, value: &TypeParam) {
    match value {
        TypeParam::Lifetime(name) => {
            out.push_str("{\"lifetime\":");
            string(out, name);
            out.push('}');
        }
        TypeParam::Type(name) => {
            out.push_str("{\"type\":");
            string(out, name);
            out.push('}');
        }
    }
}

fn param(out: &mut String, value: &Param) {
    out.push_str("{\"name\":");
    string(out, &value.name);
    out.push_str(",\"ty\":");
    ty(out, &value.ty);
    out.push('}');
}

fn effect(out: &mut String, value: &Effect) {
    string(
        out,
        match value {
            Effect::Io => "io",
            Effect::Net => "net",
            Effect::Rand => "rand",
        },
    );
}

fn field(out: &mut String, value: &Field) {
    out.push_str("{\"name\":");
    string(out, &value.name);
    out.push_str(",\"ty\":");
    ty(out, &value.ty);
    out.push_str(",\"remark\":");
    optional(
        out,
        value.remark.as_ref(),
        |out: &mut String, value: &String| string(out, value),
    );
    out.push('}');
}

fn variant(out: &mut String, value: &Variant) {
    out.push_str("{\"name\":");
    string(out, &value.name);
    out.push_str(",\"fields\":");
    list(out, &value.fields, field);
    out.push_str(",\"remark\":");
    optional(
        out,
        value.remark.as_ref(),
        |out: &mut String, value: &String| string(out, value),
    );
    out.push('}');
}

fn block(out: &mut String, value: &Block) {
    out.push_str("{\"statements\":");
    list(out, &value.statements, statement);
    out.push_str(",\"value\":");
    optional(out, value.value.as_deref(), expr);
    out.push_str(",\"value_remark\":");
    optional(
        out,
        value.value_remark.as_ref(),
        |out: &mut String, value: &String| string(out, value),
    );
    out.push_str(",\"remark\":");
    optional(
        out,
        value.remark.as_ref(),
        |out: &mut String, value: &String| string(out, value),
    );
    out.push('}');
}

fn statement(out: &mut String, value: &Statement) {
    match value {
        Statement::Let(binding) => {
            out.push_str("{\"kind\":\"let\",\"mutable\":");
            boolean(out, binding.mutable);
            out.push_str(",\"name\":");
            string(out, &binding.name);
            out.push_str(",\"ty\":");
            optional(out, binding.ty.as_ref(), ty);
            out.push_str(",\"value\":");
            expr(out, &binding.value);
            out.push_str(",\"remark\":");
            optional(
                out,
                binding.remark.as_ref(),
                |out: &mut String, value: &String| string(out, value),
            );
            out.push('}');
        }
        Statement::Assign {
            target,
            value,
            remark,
        } => {
            out.push_str("{\"kind\":\"assign\",\"target\":");
            expr(out, target);
            out.push_str(",\"value\":");
            expr(out, value);
            out.push_str(",\"remark\":");
            optional(out, remark.as_ref(), |out: &mut String, value: &String| {
                string(out, value)
            });
            out.push('}');
        }
        Statement::Expr { value, remark } => {
            out.push_str("{\"kind\":\"expr\",\"value\":");
            expr(out, value);
            out.push_str(",\"remark\":");
            optional(out, remark.as_ref(), |out: &mut String, value: &String| {
                string(out, value)
            });
            out.push('}');
        }
        Statement::Return { value, remark } => {
            out.push_str("{\"kind\":\"return\",\"value\":");
            optional(out, value.as_ref(), expr);
            out.push_str(",\"remark\":");
            optional(out, remark.as_ref(), |out: &mut String, value: &String| {
                string(out, value)
            });
            out.push('}');
        }
        Statement::Break { remark } => {
            out.push_str("{\"kind\":\"break\",\"remark\":");
            optional(out, remark.as_ref(), |out: &mut String, value: &String| {
                string(out, value)
            });
            out.push('}');
        }
        Statement::Continue { remark } => {
            out.push_str("{\"kind\":\"continue\",\"remark\":");
            optional(out, remark.as_ref(), |out: &mut String, value: &String| {
                string(out, value)
            });
            out.push('}');
        }
    }
}

fn expr(out: &mut String, value: &Expr) {
    match value {
        Expr::Int(number) => {
            out.push_str("{\"kind\":\"int\",\"value\":");
            out.push_str(&number.to_string());
            out.push('}');
        }
        Expr::Float(number) => {
            out.push_str("{\"kind\":\"float\",\"value\":");
            float(out, *number);
            out.push('}');
        }
        Expr::String(parts) => {
            out.push_str("{\"kind\":\"string\",\"parts\":");
            list(out, parts, string_part);
            out.push('}');
        }
        Expr::Bool(value) => {
            out.push_str("{\"kind\":\"bool\",\"value\":");
            boolean(out, *value);
            out.push('}');
        }
        Expr::Name(name) => {
            // A bare identifier and a `::`-separated path are one node
            // ([grammar.md](https://github.com/warp-lang/warp/blob/main/docs/grammar.md) §7): `a` is a path of one segment, so the encoder
            // never has to know a path's length before it names the node.
            out.push_str("{\"kind\":\"path\",\"path\":");
            strings(out, std::slice::from_ref(name));
            out.push('}');
        }
        Expr::Path(segments) => {
            out.push_str("{\"kind\":\"path\",\"path\":");
            strings(out, segments);
            out.push('}');
        }
        Expr::Call {
            callee,
            type_args,
            args,
        } => {
            out.push_str("{\"kind\":\"call\",\"callee\":");
            expr(out, callee);
            out.push_str(",\"type_args\":");
            list(out, type_args, ty);
            out.push_str(",\"args\":");
            list(out, args, expr);
            out.push('}');
        }
        Expr::Index { base, index } => {
            out.push_str("{\"kind\":\"index\",\"base\":");
            expr(out, base);
            out.push_str(",\"index\":");
            expr(out, index);
            out.push('}');
        }
        Expr::Field { base, name } => {
            out.push_str("{\"kind\":\"field\",\"base\":");
            expr(out, base);
            out.push_str(",\"name\":");
            string(out, name);
            out.push('}');
        }
        Expr::TupleIndex { base, index } => {
            out.push_str("{\"kind\":\"tuple_index\",\"base\":");
            expr(out, base);
            out.push_str(",\"index\":");
            out.push_str(&index.to_string());
            out.push('}');
        }
        Expr::Try(inner) => unary(out, "try", inner),
        Expr::Not(inner) => unary(out, "not", inner),
        Expr::Neg(inner) => unary(out, "neg", inner),
        Expr::Borrow(inner) => unary(out, "borrow", inner),
        Expr::BorrowMut(inner) => unary(out, "borrow_mut", inner),
        Expr::Deref(inner) => unary(out, "deref", inner),
        Expr::And(left, right) => binary(out, "and", left, right),
        Expr::Or(left, right) => binary(out, "or", left, right),
        Expr::Binary { op, left, right } => {
            out.push_str("{\"kind\":\"binary\",\"op\":");
            string(
                out,
                match op {
                    crate::tree::BinaryOp::BitOr => "|",
                    crate::tree::BinaryOp::BitXor => "^",
                    crate::tree::BinaryOp::BitAnd => "&",
                    crate::tree::BinaryOp::Eq => "==",
                    crate::tree::BinaryOp::Ne => "!=",
                    crate::tree::BinaryOp::Lt => "<",
                    crate::tree::BinaryOp::Le => "<=",
                    crate::tree::BinaryOp::Gt => ">",
                    crate::tree::BinaryOp::Ge => ">=",
                    crate::tree::BinaryOp::Shl => "<<",
                    crate::tree::BinaryOp::Shr => ">>",
                    crate::tree::BinaryOp::Add => "+",
                    crate::tree::BinaryOp::Sub => "-",
                    crate::tree::BinaryOp::Mul => "*",
                    crate::tree::BinaryOp::Div => "/",
                    crate::tree::BinaryOp::Rem => "%",
                },
            );
            out.push_str(",\"left\":");
            expr(out, left);
            out.push_str(",\"right\":");
            expr(out, right);
            out.push('}');
        }
        Expr::Cast { value, ty: target } => {
            out.push_str("{\"kind\":\"cast\",\"value\":");
            expr(out, value);
            out.push_str(",\"ty\":");
            ty(out, target);
            out.push('}');
        }
        Expr::Block(value) => {
            out.push_str("{\"kind\":\"block\",\"block\":");
            block(out, value);
            out.push('}');
        }
        Expr::If {
            condition,
            then,
            otherwise,
        } => {
            out.push_str("{\"kind\":\"if\",\"condition\":");
            expr(out, condition);
            out.push_str(",\"then\":");
            block(out, then);
            out.push_str(",\"otherwise\":");
            optional(out, otherwise.as_deref(), expr);
            out.push('}');
        }
        Expr::While { condition, body } => {
            out.push_str("{\"kind\":\"while\",\"condition\":");
            expr(out, condition);
            out.push_str(",\"body\":");
            block(out, body);
            out.push('}');
        }
        Expr::For {
            pattern,
            iterable,
            body,
        } => {
            out.push_str("{\"kind\":\"for\",\"pattern\":");
            self::pattern(out, pattern);
            out.push_str(",\"iterable\":");
            expr(out, iterable);
            out.push_str(",\"body\":");
            block(out, body);
            out.push('}');
        }
        Expr::Match { scrutinee, arms } => {
            out.push_str("{\"kind\":\"match\",\"scrutinee\":");
            expr(out, scrutinee);
            out.push_str(",\"arms\":");
            list(out, arms, arm);
            out.push('}');
        }
        Expr::StructLit { name, fields } => {
            out.push_str("{\"kind\":\"struct_lit\",\"name\":");
            string(out, name);
            out.push_str(",\"fields\":");
            initials(out, fields);
            out.push('}');
        }
        Expr::ErrorLit { name, fields } => {
            out.push_str("{\"kind\":\"error_lit\",\"name\":");
            string(out, name);
            out.push_str(",\"fields\":");
            initials(out, fields);
            out.push('}');
        }
        Expr::Tuple(items) => {
            out.push_str("{\"kind\":\"tuple\",\"items\":");
            list(out, items, expr);
            out.push('}');
        }
        Expr::Unit => out.push_str("{\"kind\":\"unit\"}"),
    }
}

fn unary(out: &mut String, kind: &str, inner: &Expr) {
    out.push_str("{\"kind\":");
    string(out, kind);
    out.push_str(",\"value\":");
    expr(out, inner);
    out.push('}');
}

fn binary(out: &mut String, kind: &str, left: &Expr, right: &Expr) {
    out.push_str("{\"kind\":");
    string(out, kind);
    out.push_str(",\"left\":");
    expr(out, left);
    out.push_str(",\"right\":");
    expr(out, right);
    out.push('}');
}

fn initials(out: &mut String, fields: &[(String, Expr)]) {
    out.push('[');
    for (at, (name, value)) in fields.iter().enumerate() {
        if at > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":");
        string(out, name);
        out.push_str(",\"value\":");
        expr(out, value);
        out.push('}');
    }
    out.push(']');
}

fn string_part(out: &mut String, value: &StringPart) {
    match value {
        StringPart::Text(text) => {
            out.push_str("{\"text\":");
            string(out, text);
            out.push('}');
        }
        StringPart::Expr(value) => {
            out.push_str("{\"expr\":");
            expr(out, value);
            out.push('}');
        }
    }
}

fn arm(out: &mut String, value: &Arm) {
    out.push_str("{\"pattern\":");
    pattern(out, &value.pattern);
    out.push_str(",\"value\":");
    expr(out, &value.value);
    out.push_str(",\"remark\":");
    optional(
        out,
        value.remark.as_ref(),
        |out: &mut String, value: &String| string(out, value),
    );
    out.push('}');
}

fn pattern(out: &mut String, value: &Pattern) {
    match value {
        Pattern::Wild => out.push_str("{\"kind\":\"wild\"}"),
        Pattern::Lit(literal) => {
            out.push_str("{\"kind\":\"lit\",\"value\":");
            literal_of(out, literal);
            out.push('}');
        }
        Pattern::Bind(name) => {
            out.push_str("{\"kind\":\"bind\",\"name\":");
            string(out, name);
            out.push('}');
        }
        Pattern::Variant { path, fields } => {
            out.push_str("{\"kind\":\"variant\",\"path\":");
            strings(out, path);
            out.push_str(",\"fields\":");
            match fields {
                None => out.push_str("null"),
                Some(fields) => {
                    out.push('[');
                    for (at, (name, pattern)) in fields.iter().enumerate() {
                        if at > 0 {
                            out.push(',');
                        }
                        out.push_str("{\"name\":");
                        string(out, name);
                        out.push_str(",\"pattern\":");
                        optional(out, pattern.as_ref(), self::pattern);
                        out.push('}');
                    }
                    out.push(']');
                }
            }
            out.push('}');
        }
        Pattern::Tuple(items) => {
            out.push_str("{\"kind\":\"tuple\",\"items\":");
            list(out, items, self::pattern);
            out.push('}');
        }
    }
}

fn literal_of(out: &mut String, value: &Lit) {
    match value {
        Lit::Int(number) => {
            out.push_str("{\"kind\":\"int\",\"value\":");
            out.push_str(&number.to_string());
            out.push('}');
        }
        Lit::Float(number) => {
            out.push_str("{\"kind\":\"float\",\"value\":");
            float(out, *number);
            out.push('}');
        }
        Lit::String(text) => {
            out.push_str("{\"kind\":\"string\",\"value\":");
            string(out, text);
            out.push('}');
        }
        Lit::Bool(value) => {
            out.push_str("{\"kind\":\"bool\",\"value\":");
            boolean(out, *value);
            out.push('}');
        }
    }
}

fn ty(out: &mut String, value: &Ty) {
    match value {
        Ty::Prim(prim) => {
            out.push_str("{\"kind\":\"prim\",\"name\":");
            string(out, prim.name());
            out.push('}');
        }
        Ty::Named { path, args } => {
            out.push_str("{\"kind\":\"named\",\"path\":");
            strings(out, path);
            out.push_str(",\"args\":");
            list(out, args, ty);
            out.push('}');
        }
        Ty::Ref {
            lifetime,
            ty: inner,
        } => reference(out, "ref", lifetime, inner),
        Ty::RefMut {
            lifetime,
            ty: inner,
        } => reference(out, "ref_mut", lifetime, inner),
        Ty::Tuple(items) => {
            out.push_str("{\"kind\":\"tuple\",\"items\":");
            list(out, items, ty);
            out.push('}');
        }
        Ty::Unit => out.push_str("{\"kind\":\"unit\"}"),
        Ty::Fn { params, returns } => {
            out.push_str("{\"kind\":\"fn\",\"params\":");
            list(out, params, ty);
            out.push_str(",\"returns\":");
            ty(out, returns);
            out.push('}');
        }
        Ty::Union(arms) => {
            out.push_str("{\"kind\":\"union\",\"arms\":");
            list(out, arms, ty);
            out.push('}');
        }
    }
}

fn reference(out: &mut String, kind: &str, lifetime: &Option<String>, inner: &Ty) {
    out.push_str("{\"kind\":");
    string(out, kind);
    out.push_str(",\"lifetime\":");
    optional(
        out,
        lifetime.as_ref(),
        |out: &mut String, value: &String| string(out, value),
    );
    out.push_str(",\"ty\":");
    ty(out, inner);
    out.push('}');
}

// --- primitives: lists, optionals, numbers, and strings ---------------------

fn list<T>(out: &mut String, items: &[T], each: impl Fn(&mut String, &T)) {
    out.push('[');
    for (at, item) in items.iter().enumerate() {
        if at > 0 {
            out.push(',');
        }
        each(out, item);
    }
    out.push(']');
}

fn optional<T>(out: &mut String, value: Option<&T>, each: impl Fn(&mut String, &T)) {
    match value {
        Some(value) => each(out, value),
        None => out.push_str("null"),
    }
}

fn strings(out: &mut String, values: &[String]) {
    out.push('[');
    for (at, value) in values.iter().enumerate() {
        if at > 0 {
            out.push(',');
        }
        string(out, value);
    }
    out.push(']');
}

fn boolean(out: &mut String, value: bool) {
    out.push_str(if value { "true" } else { "false" });
}

/// A float as a JSON number that reads back as the same value.
fn float(out: &mut String, value: Float) {
    let number = value.value();
    if number.is_finite() {
        out.push_str(&format!("{number:?}"));
    } else {
        // A literal cannot be non-finite in source, but a tree a client built
        // can hold one; `null` is the only JSON number-shaped thing left.
        out.push_str("null");
    }
}

/// A string with `"` and `\` escaped and every control character as `\u00XX`.
fn string(out: &mut String, value: &str) {
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            character if character <= '\u{1f}' => {
                out.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => out.push(character),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser;

    /// The canonical bytes of a function whose body is `source`.
    fn function(source: &str) -> String {
        let text = format!("module a\n\nfn f() -> Int {{\n    {source}\n}}\n");
        let (file, diagnostics) = parser::parse_text("a.warp", &text);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        item(&file.items[0])
    }

    #[test]
    fn a_bare_identifier_is_a_path_of_one_segment() {
        assert!(function("a").contains(r#"{"kind":"path","path":["a"]}"#));
        assert!(function("a::b").contains(r#"{"kind":"path","path":["a","b"]}"#));
        assert!(!function("a").contains(r#""kind":"name""#));
    }

    #[test]
    fn a_case_pattern_carries_a_path_the_way_a_type_does() {
        let matched = function("match p {\n        std::IoError => 0\n        Empty => 1\n    }");

        assert!(
            matched.contains(r#"{"kind":"variant","path":["std","IoError"],"fields":null}"#),
            "{matched}"
        );
        assert!(
            matched.contains(r#"{"kind":"variant","path":["Empty"],"fields":null}"#),
            "{matched}"
        );
        assert!(!matched.contains(r#""kind":"variant","name""#), "{matched}");
    }
}
