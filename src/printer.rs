//! The printer: a tree into the one text the canonical form allows ([grammar.md] §8).
//!
//! The printer is total — every tree prints — and it is a function of the tree
//! alone: the tree holds no spans and no formatting, so nothing here can depend
//! on what the source looked like. Every choice §8 would otherwise leave open is
//! a rule instead, which is what makes `parse(print(t)) == t` checkable rather
//! than aspirational.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use crate::tree::{
    Arm, BinaryOp, Block, Effect, Expr, Field, File, Item, Param, Pattern, Statement, StringPart,
    Ty, TypeParam, Variant,
};

/// Prints a whole file, ending with a newline.
pub fn print(file: &File) -> String {
    let mut out = String::new();
    out.push_str("module ");
    out.push_str(&file.module.join("::"));
    out.push('\n');

    for item in &file.items {
        out.push('\n');
        item_text(&mut out, item);
    }

    out
}

/// Prints one item, and the examples bound to it, with no trailing blank line.
pub fn item_text(out: &mut String, item: &Item) {
    for line in item.doc() {
        out.push_str("//");
        if !line.is_empty() {
            out.push(' ');
            out.push_str(line);
        }
        out.push('\n');
    }

    match item {
        Item::Fn(function) => {
            let mut head = String::new();
            if function.public {
                head.push_str("pub ");
            }
            head.push_str("fn ");
            head.push_str(&function.name);
            head.push_str(&type_params(&function.type_params));
            head.push('(');
            head.push_str(&params(&function.params));
            head.push_str(") -> ");
            head.push_str(&ty(&function.returns));
            head.push_str(&effect_clause(&function.effects));
            if let Some(condition) = &function.requires {
                head.push_str(" requires ");
                head.push_str(&expr(condition, 0));
            }
            if let Some(condition) = &function.ensures {
                head.push_str(" ensures ");
                head.push_str(&expr(condition, 0));
            }
            let text = format!("{head} {}", block(&function.body, 0));
            out.push_str(&remark_on_first_line(&text, &function.remark));
            out.push('\n');
        }
        Item::Primitive(function) => {
            if function.public {
                out.push_str("pub ");
            }
            out.push_str("primitive fn ");
            out.push_str(&function.name);
            out.push_str(&type_params(&function.type_params));
            out.push('(');
            out.push_str(&params(&function.params));
            out.push_str(") -> ");
            out.push_str(&ty(&function.returns));
            out.push_str(&effect_clause(&function.effects));
            if let Some(remark) = &function.remark {
                out.push_str(" // ");
                out.push_str(remark);
            }
            out.push('\n');
        }
        Item::Type(item) => {
            if item.public {
                out.push_str("pub ");
            }
            out.push_str("type ");
            out.push_str(&item.name);
            out.push_str(&type_params(&item.type_params));
            out.push_str(" {");
            if let Some(remark) = &item.remark {
                out.push_str(" // ");
                out.push_str(remark);
            }
            out.push('\n');
            for field in &item.fields {
                out.push_str(&indent(1));
                out.push_str(&field_text(field));
                out.push('\n');
            }
            for variant in &item.variants {
                out.push_str(&indent(1));
                out.push_str(&remark_on_first_line(
                    &variant_text(variant),
                    &variant.remark,
                ));
                out.push('\n');
            }
            out.push('}');
            if let Some(remark) = &item.close_remark {
                out.push_str(" // ");
                out.push_str(remark);
            }
            out.push('\n');
        }
        Item::Error(item) => {
            if item.public {
                out.push_str("pub ");
            }
            out.push_str("error ");
            out.push_str(&item.name);
            if item.fields.is_empty() {
                if let Some(remark) = &item.remark {
                    out.push_str(" // ");
                    out.push_str(remark);
                }
                out.push('\n');
            } else {
                if let Some(remark) = &item.remark {
                    out.push_str(" // ");
                    out.push_str(remark);
                }
                out.push_str(" {\n");
                for field in &item.fields {
                    out.push_str(&indent(1));
                    out.push_str(&field_text(field));
                    out.push('\n');
                }
                out.push_str("}\n");
            }
        }
        Item::Const(item) => {
            if item.public {
                out.push_str("pub ");
            }
            out.push_str("const ");
            out.push_str(&item.name);
            out.push_str(": ");
            out.push_str(&ty(&item.ty));
            out.push_str(" = ");
            out.push_str(&expr(&item.value, 0));
            if let Some(remark) = &item.remark {
                out.push_str(" // ");
                out.push_str(remark);
            }
            out.push('\n');
        }
        Item::Instruction(item) => {
            out.push_str("instruction ");
            out.push_str(&item.name);
            if !item.items.is_empty() {
                out.push_str(" for [");
                out.push_str(&item.items.join(", "));
                out.push(']');
            }
            if let Some(remark) = &item.remark {
                out.push_str(" // ");
                out.push_str(remark);
            }
            out.push_str(" {\n");
            out.push_str(&indent(1));
            out.push_str(&string_literal(&[StringPart::Text(item.text.clone())]));
            out.push('\n');
            out.push('}');
            if let Some(remark) = &item.close_remark {
                out.push_str(" // ");
                out.push_str(remark);
            }
            out.push('\n');
        }
        Item::Skill(item) => {
            out.push_str("skill ");
            out.push_str(&item.name);
            out.push_str(" for [");
            out.push_str(&item.items.join(", "));
            out.push(']');
            if let Some(remark) = &item.remark {
                out.push_str(" // ");
                out.push_str(remark);
            }
            out.push_str(" {\n");
            out.push_str(&indent(1));
            out.push_str(&string_literal(&[StringPart::Text(item.text.clone())]));
            out.push('\n');
            out.push('}');
            if let Some(remark) = &item.close_remark {
                out.push_str(" // ");
                out.push_str(remark);
            }
            out.push('\n');
        }
    }

    for example in item.examples() {
        let text = format!(
            "example {} {}",
            string_literal(&[StringPart::Text(example.name.clone())]),
            block(&example.body, 0)
        );
        out.push('\n');
        out.push_str(&remark_on_first_line(&text, &example.remark));
        out.push('\n');
    }
}

fn type_params(params: &[TypeParam]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let names: Vec<String> = params
        .iter()
        .map(|param| match param {
            TypeParam::Lifetime(name) => name.clone(),
            TypeParam::Type(name) => name.clone(),
        })
        .collect();
    format!("<{}>", names.join(", "))
}

fn params(params: &[Param]) -> String {
    params
        .iter()
        .map(|param| format!("{}: {}", param.name, ty(&param.ty)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn effect_clause(effects: &[Effect]) -> String {
    if effects.is_empty() {
        return String::new();
    }
    let names: Vec<&str> = effects
        .iter()
        .map(|effect| match effect {
            Effect::Io => "io",
            Effect::Net => "net",
            Effect::Rand => "rand",
        })
        .collect();
    format!(" effect {{{}}}", names.join(", "))
}

fn field_text(field: &Field) -> String {
    let text = format!("{}: {}", field.name, ty(&field.ty));
    remark_on_last_line(&text, &field.remark)
}

fn variant_text(variant: &Variant) -> String {
    if variant.fields.is_empty() {
        return variant.name.clone();
    }
    let fields: Vec<String> = variant.fields.iter().map(field_text).collect();
    format!(
        "{} {{\n{}{}\n{}}}",
        variant.name,
        indent(2),
        fields.join(&format!("\n{}", indent(2))),
        indent(1)
    )
}

fn indent(level: usize) -> String {
    "    ".repeat(level)
}

/// The remark at the end of a text's first line (§8 rule 6).
fn remark_on_first_line(text: &str, remark: &Option<String>) -> String {
    let Some(remark) = remark else {
        return text.to_owned();
    };
    match text.find('\n') {
        Some(at) => format!("{} // {}{}", &text[..at], remark, &text[at..]),
        None => format!("{text} // {remark}"),
    }
}

/// The remark at the end of a text's last line.
fn remark_on_last_line(text: &str, remark: &Option<String>) -> String {
    let Some(remark) = remark else {
        return text.to_owned();
    };
    match text.rfind('\n') {
        Some(at) => format!("{} // {}{}", &text[..at], remark, &text[at..]),
        None => format!("{text} // {remark}"),
    }
}

/// A block, with its opening brace first and its closing brace at `level`.
fn block(block: &Block, level: usize) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    for statement in &block.statements {
        out.push_str(&indent(level + 1));
        out.push_str(&statement_text(statement, level + 1));
        out.push('\n');
    }
    if let Some(value) = &block.value {
        out.push_str(&indent(level + 1));
        let text = expr(value, level + 1);
        out.push_str(&remark_on_last_line(&text, &block.value_remark));
        out.push('\n');
    }
    out.push_str(&indent(level));
    out.push('}');
    out.push_str(&match &block.remark {
        Some(remark) => format!(" // {remark}"),
        None => String::new(),
    });
    out
}

fn statement_text(statement: &Statement, level: usize) -> String {
    match statement {
        Statement::Let(binding) => {
            let mut text = String::from("let ");
            if binding.mutable {
                text.push_str("mut ");
            }
            text.push_str(&binding.name);
            if let Some(ty) = &binding.ty {
                text.push_str(": ");
                text.push_str(&self::ty(ty));
            }
            text.push_str(" = ");
            text.push_str(&expr(&binding.value, level));
            remark_on_last_line(&text, &binding.remark)
        }
        Statement::Assign {
            target,
            value,
            remark,
        } => remark_on_last_line(
            &format!("{} = {}", expr(target, level), expr(value, level)),
            remark,
        ),
        Statement::Expr { value, remark } => remark_on_last_line(&expr(value, level), remark),
        Statement::Return { value, remark } => remark_on_last_line(
            &match value {
                Some(value) => format!("return {}", expr(value, level)),
                None => "return".to_owned(),
            },
            remark,
        ),
        Statement::Break { remark } => remark_on_last_line("break", remark),
        Statement::Continue { remark } => remark_on_last_line("continue", remark),
    }
}

// --- expressions -------------------------------------------------------------

/// The precedence of each row of §5's table; a higher number binds tighter.
mod prec {
    pub const TRY: u8 = 1;
    pub const OR: u8 = 2;
    pub const AND: u8 = 3;
    pub const BIT_OR: u8 = 4;
    pub const BIT_XOR: u8 = 5;
    pub const BIT_AND: u8 = 6;
    pub const EQUALITY: u8 = 7;
    pub const COMPARISON: u8 = 8;
    pub const SHIFT: u8 = 9;
    pub const ADDITIVE: u8 = 10;
    pub const MULTIPLICATIVE: u8 = 11;
    pub const CAST: u8 = 12;
    pub const UNARY: u8 = 13;
    pub const POSTFIX: u8 = 14;
    pub const ATOM: u8 = 15;
}

/// An expression, parenthesized when its own row binds looser than its parent's.
fn expr(value: &Expr, level: usize) -> String {
    expr_at(value, level, 0)
}

fn expr_at(value: &Expr, level: usize, parent: u8) -> String {
    let own = precedence(value);
    let text = inline_or_block(value, level);
    if own < parent {
        return format!("({text})");
    }
    text
}

fn inline_or_block(value: &Expr, level: usize) -> String {
    match value {
        Expr::Int(number) => number.to_string(),
        Expr::Float(number) => format!("{:?}", number.value()),
        Expr::String(parts) => string_literal(parts),
        Expr::Bool(value) => value.to_string(),
        Expr::Name(name) => name.clone(),
        Expr::Path(segments) => segments.join("::"),
        Expr::Call {
            callee,
            type_args,
            args,
        } => {
            let mut text = expr_at(callee, level, prec::POSTFIX);
            if !type_args.is_empty() {
                let type_args: Vec<String> = type_args.iter().map(ty_nested).collect();
                text.push_str("::<");
                text.push_str(&type_args.join(", "));
                text.push('>');
            }
            text.push('(');
            text.push_str(&arguments(args, level));
            text.push(')');
            text
        }
        Expr::Index { base, index } => format!(
            "{}[{}]",
            expr_at(base, level, prec::POSTFIX),
            expr(index, level)
        ),
        Expr::Field { base, name } => {
            format!("{}.{}", expr_at(base, level, prec::POSTFIX), name)
        }
        Expr::TupleIndex { base, index } => {
            format!("{}.{}", expr_at(base, level, prec::POSTFIX), index)
        }
        Expr::Try(inner) => format!("try {}", expr_at(inner, level, prec::TRY)),
        Expr::Not(inner) => format!("!{}", expr_at(inner, level, prec::UNARY)),
        Expr::Neg(inner) => format!("-{}", expr_at(inner, level, prec::UNARY)),
        Expr::Borrow(inner) => format!("&{}", expr_at(inner, level, prec::UNARY)),
        Expr::BorrowMut(inner) => format!("&mut {}", expr_at(inner, level, prec::UNARY)),
        Expr::Deref(inner) => format!("*{}", expr_at(inner, level, prec::UNARY)),
        Expr::And(left, right) => format!(
            "{} && {}",
            expr_at(left, level, prec::AND),
            expr_at(right, level, prec::AND + 1)
        ),
        Expr::Or(left, right) => format!(
            "{} || {}",
            expr_at(left, level, prec::OR),
            expr_at(right, level, prec::OR + 1)
        ),
        Expr::Binary { op, left, right } => {
            let own = operator_precedence(*op);
            let (left_parent, right_parent) = if is_associative(*op) {
                (own, own + 1)
            } else {
                (own + 1, own + 1)
            };
            format!(
                "{} {} {}",
                expr_at(left, level, left_parent),
                operator(*op),
                expr_at(right, level, right_parent)
            )
        }
        Expr::Cast { value, ty: target } => format!(
            "{} as {}",
            expr_at(value, level, prec::CAST),
            ty_nested(target)
        ),
        Expr::Block(block) => block_text(block, level),
        Expr::If {
            condition,
            then,
            otherwise,
        } => {
            let mut text = format!("if {} {}", expr(condition, level), block(then, level));
            let mut tail: Option<&Expr> = otherwise.as_deref();
            while let Some(inner) = tail {
                match inner {
                    Expr::If {
                        condition,
                        then,
                        otherwise,
                    } => {
                        text.push_str(&format!(
                            " else if {} {}",
                            expr(condition, level),
                            block(then, level)
                        ));
                        tail = otherwise.as_deref();
                    }
                    other => {
                        text.push_str(" else ");
                        text.push_str(&block_text_of(other, level));
                        tail = None;
                    }
                }
            }
            text
        }
        Expr::While { condition, body } => {
            format!("while {} {}", expr(condition, level), block(body, level))
        }
        Expr::For {
            pattern,
            iterable,
            body,
        } => format!(
            "for {} in {} {}",
            pattern_text(pattern),
            expr(iterable, level),
            block(body, level)
        ),
        Expr::Match { scrutinee, arms } => {
            let mut text = format!("match {} {{\n", expr(scrutinee, level));
            for arm in arms {
                text.push_str(&arm_text(arm, level + 1));
                text.push('\n');
            }
            text.push_str(&indent(level));
            text.push('}');
            text
        }
        Expr::StructLit { name, fields } => {
            let init: Vec<String> = fields
                .iter()
                .map(|(name, value)| format!("{}: {}", name, expr(value, level)))
                .collect();
            format!("{} {{ {} }}", name, init.join(", "))
        }
        Expr::ErrorLit { name, fields } => {
            if fields.is_empty() {
                format!("error {}", name)
            } else {
                let init: Vec<String> = fields
                    .iter()
                    .map(|(name, value)| format!("{}: {}", name, expr(value, level)))
                    .collect();
                format!("error {} {{ {} }}", name, init.join(", "))
            }
        }
        Expr::Tuple(items) => {
            let items: Vec<String> = items.iter().map(|item| expr(item, level)).collect();
            if items.len() == 1 {
                format!("({},)", items[0])
            } else {
                format!("({})", items.join(", "))
            }
        }
        Expr::Unit => "()".to_owned(),
    }
}

fn block_text_of(value: &Expr, level: usize) -> String {
    match value {
        Expr::Block(block) => block_text(block, level),
        other => inline_or_block(other, level),
    }
}

fn block_text(value: &Block, level: usize) -> String {
    block(value, level)
}

fn arguments(args: &[Expr], level: usize) -> String {
    args.iter()
        .map(|argument| expr(argument, level))
        .collect::<Vec<_>>()
        .join(", ")
}

fn arm_text(arm: &Arm, level: usize) -> String {
    let text = format!(
        "{}{} => {}",
        indent(level),
        pattern_text(&arm.pattern),
        match &arm.value {
            Expr::Block(block) => block_text(block, level),
            other => expr(other, level),
        }
    );
    remark_on_last_line(&text, &arm.remark)
}

fn precedence(value: &Expr) -> u8 {
    match value {
        Expr::Try(_) => prec::TRY,
        Expr::Or(..) => prec::OR,
        Expr::And(..) => prec::AND,
        Expr::Binary { op, .. } => operator_precedence(*op),
        Expr::Cast { .. } => prec::CAST,
        Expr::Not(_) | Expr::Neg(_) | Expr::Borrow(_) | Expr::BorrowMut(_) | Expr::Deref(_) => {
            prec::UNARY
        }
        Expr::Call { .. } | Expr::Index { .. } | Expr::Field { .. } | Expr::TupleIndex { .. } => {
            prec::POSTFIX
        }
        _ => prec::ATOM,
    }
}

fn operator_precedence(op: BinaryOp) -> u8 {
    match op {
        BinaryOp::BitOr => prec::BIT_OR,
        BinaryOp::BitXor => prec::BIT_XOR,
        BinaryOp::BitAnd => prec::BIT_AND,
        BinaryOp::Eq | BinaryOp::Ne => prec::EQUALITY,
        BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => prec::COMPARISON,
        BinaryOp::Shl | BinaryOp::Shr => prec::SHIFT,
        BinaryOp::Add | BinaryOp::Sub => prec::ADDITIVE,
        BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => prec::MULTIPLICATIVE,
    }
}

fn is_associative(op: BinaryOp) -> bool {
    !matches!(
        op,
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
    )
}

fn operator(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::BitOr => "|",
        BinaryOp::BitXor => "^",
        BinaryOp::BitAnd => "&",
        BinaryOp::Eq => "==",
        BinaryOp::Ne => "!=",
        BinaryOp::Lt => "<",
        BinaryOp::Le => "<=",
        BinaryOp::Gt => ">",
        BinaryOp::Ge => ">=",
        BinaryOp::Shl => "<<",
        BinaryOp::Shr => ">>",
        BinaryOp::Add => "+",
        BinaryOp::Sub => "-",
        BinaryOp::Mul => "*",
        BinaryOp::Div => "/",
        BinaryOp::Rem => "%",
    }
}

// --- patterns, types, and strings -------------------------------------------

fn pattern_text(pattern: &Pattern) -> String {
    match pattern {
        Pattern::Wild => "_".to_owned(),
        Pattern::Lit(literal) => match literal {
            crate::tree::Lit::Int(number) => number.to_string(),
            crate::tree::Lit::Float(number) => format!("{:?}", number.value()),
            crate::tree::Lit::String(text) => string_literal(&[StringPart::Text(text.clone())]),
            crate::tree::Lit::Bool(value) => value.to_string(),
        },
        Pattern::Bind(name) => name.clone(),
        Pattern::Variant { path, fields } => {
            let text = path.join("::");
            match fields {
                None => text,
                Some(fields) => {
                    let fields: Vec<String> = fields
                        .iter()
                        .map(|(field, pattern)| match pattern {
                            Some(Pattern::Bind(bound)) if bound == field => bound.clone(),
                            Some(pattern) => format!("{}: {}", field, pattern_text(pattern)),
                            None => field.clone(),
                        })
                        .collect();
                    format!("{} {{ {} }}", text, fields.join(", "))
                }
            }
        }
        Pattern::Tuple(patterns) => {
            let patterns: Vec<String> = patterns.iter().map(pattern_text).collect();
            if patterns.len() == 1 {
                format!("({},)", patterns[0])
            } else {
                format!("({})", patterns.join(", "))
            }
        }
    }
}

/// A type in a position where a `fn` type's return would swallow what follows.
fn ty_nested(value: &Ty) -> String {
    match value {
        Ty::Fn { .. } | Ty::Union(_) => format!("({})", ty(value)),
        other => ty(other),
    }
}

fn ty(value: &Ty) -> String {
    match value {
        Ty::Prim(prim) => prim.name().to_owned(),
        Ty::Named { path, args } => {
            let mut text = path.join("::");
            if !args.is_empty() {
                let args: Vec<String> = args.iter().map(ty_nested).collect();
                text.push('<');
                text.push_str(&args.join(", "));
                text.push('>');
            }
            text
        }
        Ty::Ref {
            lifetime,
            ty: inner,
        } => {
            format!("&{}{}", lifetime_text(lifetime), ty_nested(inner))
        }
        Ty::RefMut {
            lifetime,
            ty: inner,
        } => {
            format!("&{}mut {}", lifetime_text(lifetime), ty_nested(inner))
        }
        Ty::Tuple(items) => {
            let items: Vec<String> = items.iter().map(ty_nested).collect();
            if items.len() == 1 {
                format!("({},)", items[0])
            } else {
                format!("({})", items.join(", "))
            }
        }
        Ty::Unit => "()".to_owned(),
        Ty::Fn { params, returns } => {
            let params: Vec<String> = params.iter().map(ty).collect();
            format!("fn({}) -> {}", params.join(", "), ty(returns))
        }
        Ty::Union(arms) => {
            let arms: Vec<String> = arms
                .iter()
                .map(|arm| match arm {
                    Ty::Fn { .. } => format!("({})", ty(arm)),
                    other => ty(other),
                })
                .collect();
            arms.join(" | ")
        }
    }
}

fn lifetime_text(lifetime: &Option<String>) -> String {
    match lifetime {
        Some(lifetime) => format!("{lifetime} "),
        None => String::new(),
    }
}

/// A string in its smallest escape set (§8 rule 8), quotes included.
fn string_literal(parts: &[StringPart]) -> String {
    let mut out = String::from("\"");
    for part in parts {
        match part {
            StringPart::Text(text) => {
                for character in text.chars() {
                    match character {
                        '\\' => out.push_str("\\\\"),
                        '"' => out.push_str("\\\""),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        '{' => out.push_str("{{"),
                        '}' => out.push_str("}}"),
                        character if character.is_control() => {
                            out.push_str(&format!("\\u{{{:x}}}", character as u32));
                        }
                        character => out.push(character),
                    }
                }
            }
            StringPart::Expr(expression) => {
                out.push('{');
                out.push_str(&expr(expression, 0));
                out.push('}');
            }
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer;
    use crate::parser;
    use crate::tree::{Fn, Lit, Prim};

    fn printed(source: &str) -> String {
        let (tokens, lexical) = lexer::lex("a.warp", source);
        assert!(lexical.is_empty(), "{lexical:?}");
        let (tree, diagnostics) = parser::parse("a.warp", source, &tokens);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        print(&tree)
    }

    /// Parses `source`, prints it, and reads the printed text back.
    fn round_trip(source: &str) -> (String, String) {
        let text = printed(source);
        let (tokens, _) = lexer::lex("a.warp", &text);
        let (tree, diagnostics) = parser::parse("a.warp", &text, &tokens);
        assert!(
            diagnostics.is_empty(),
            "printed text has diagnostics: {diagnostics:?}\n{text}"
        );
        (text.clone(), print(&tree))
    }

    #[test]
    fn an_item_is_a_block_of_text_with_one_blank_line_between_items() {
        let text =
            printed("module a\n\nfn f() -> Unit {\n    ()\n}\n\nfn g() -> Unit {\n    ()\n}\n");

        assert_eq!(
            text,
            "module a\n\nfn f() -> Unit {\n    ()\n}\n\nfn g() -> Unit {\n    ()\n}\n"
        );
    }

    #[test]
    fn a_wrapped_line_is_never_printed() {
        let text = printed(
            "module a\n\nfn f(a: Int, b: Int, c: Int, d: Int, e: Int, g: Int) -> Int {\n    a + b + c + d + e + g\n}\n",
        );

        assert!(text.contains("\n    a + b + c + d + e + g\n"), "{text}");
    }

    #[test]
    fn operators_have_one_space_and_unary_operators_none() {
        let text = printed(
            "module a

fn f(x: Int) -> Int {
    -x+!x
}
",
        );

        assert!(
            text.contains(
                "    -x + !x
"
            ),
            "{text}"
        );
    }

    #[test]
    fn numbers_print_in_decimal_whatever_base_they_were_written_in() {
        let text = printed(
            "module a\n\nconst a: U32 = 0x5741\nconst b: U32 = 0o17\nconst c: U32 = 0b1010\nconst d: U32 = 1_000\n",
        );

        assert!(text.contains("const a: U32 = 22337"), "{text}");
        assert!(text.contains("const b: U32 = 15"), "{text}");
        assert!(text.contains("const c: U32 = 10"), "{text}");
        assert!(text.contains("const d: U32 = 1000"), "{text}");
    }

    #[test]
    fn a_float_reads_back_as_the_same_value() {
        let (text, again) = round_trip("module a\n\nconst x: F64 = 1.5e3\n");

        assert!(text.contains("const x: F64 = 1500.0"), "{text}");
        assert_eq!(text, again);
    }

    #[test]
    fn else_follows_the_closing_brace_of_its_if() {
        let text = printed(
            "module a\n\nfn f(x: Int) -> Int {\n    if x > 0 {\n        1\n    } else if x < 0 {\n        2\n    } else {\n        3\n    }\n}\n",
        );

        assert!(text.contains("    } else if x < 0 {\n"), "{text}");
        assert!(text.contains("    } else {\n"), "{text}");
        assert!(!text.contains("}\n    else"), "{text}");
    }

    #[test]
    fn a_string_prints_with_the_smallest_escape_set() {
        let text = printed("module a\n\nfn f() -> String {\n    \"a\\tb\\u{1}{{literal}}\"\n}\n");

        assert!(text.contains("\"a\\tb\\u{1}{{literal}}\""), "{text}");
    }

    #[test]
    fn an_interpolation_prints_its_expression() {
        let text = printed("module a\n\nfn f(name: &String) -> String {\n    \"hi {name}\"\n}\n");

        assert!(text.contains("\"hi {name}\""), "{text}");
    }

    #[test]
    fn try_and_a_cast_each_take_one_space() {
        let text = printed("module a\n\nfn f(x: Int) -> Int {\n    try g(x) as Int\n}\n");

        assert!(text.contains("    try g(x) as Int\n"), "{text}");
    }

    #[test]
    fn doc_text_prints_above_the_item() {
        let text = printed("module a\n\n// One.\n// Two.\nfn f() -> Unit {\n    ()\n}\n");

        assert!(
            text.contains("// One.\n// Two.\nfn f() -> Unit {"),
            "{text}"
        );
    }

    #[test]
    fn a_tree_a_client_constructed_prints_too() {
        let tree = File {
            module: vec!["a".to_owned()],
            items: vec![Item::Fn(Fn {
                public: true,
                name: "f".to_owned(),
                type_params: Vec::new(),
                params: vec![Param {
                    name: "x".to_owned(),
                    ty: Ty::Prim(Prim::Int),
                }],
                returns: Ty::Union(vec![
                    Ty::Prim(Prim::Int),
                    Ty::Named {
                        path: vec!["Bad".to_owned()],
                        args: Vec::new(),
                    },
                ]),
                effects: vec![Effect::Io],
                requires: None,
                ensures: None,
                body: Block {
                    statements: Vec::new(),
                    value: Some(Box::new(Expr::Name("x".to_owned()))),
                    value_remark: None,
                    remark: None,
                },
                examples: Vec::new(),
                doc: vec!["A tree from a patch.".to_owned()],
                remark: None,
            })],
        };

        assert_eq!(
            print(&tree),
            "module a\n\n// A tree from a patch.\npub fn f(x: Int) -> Int | Bad effect {io} {\n    x\n}\n"
        );
    }

    #[test]
    fn precedence_is_restored_by_parentheses_where_it_matters() {
        let text = printed(
            "module a\n\nfn f(a: Bool, b: Bool, c: Bool) -> Bool {\n    (a || b) && c\n}\n",
        );

        assert!(text.contains("    (a || b) && c\n"), "{text}");
    }

    #[test]
    fn a_pattern_literal_and_a_binding_print_as_written() {
        let text = printed(
            "module a\n\nfn f(p: (Int, Int)) -> Int {\n    match p {\n        (0, x) => x\n        (1, _) => 2\n    }\n}\n",
        );

        assert!(text.contains("        (0, x) => x\n"), "{text}");
        assert!(text.contains("        (1, _) => 2\n"), "{text}");
    }

    #[test]
    fn a_remark_prints_at_the_end_of_the_line_it_belongs_to() {
        let text = printed(
            "module a\n\nfn f() -> Int {\n    let x = 1 // the binding\n    x // the value\n}\n",
        );

        assert!(text.contains("    let x = 1 // the binding\n"), "{text}");
        assert!(text.contains("    x // the value\n"), "{text}");
    }

    #[test]
    fn two_programs_that_differ_only_in_where_a_remark_sits_print_differently() {
        let first = printed(
            "module a\n\nfn f() -> Int {\n    let x = 1 // note\n    let y = 2\n    x\n}\n",
        );
        let second = printed(
            "module a\n\nfn f() -> Int {\n    let x = 1\n    let y = 2 // note\n    x\n}\n",
        );

        assert_ne!(first, second);
    }

    #[test]
    fn printing_is_idempotent_and_the_tree_survives_it() {
        let (text, again) = round_trip(
            "module a::b\n\n// Docs.\ntype Shape {\n    Dot {\n        at: Point\n    }\n}\n\nerror Bad {\n    got: U32\n}\n\nconst n: U32 = 0x10\n\nprimitive fn read(path: &String) -> Bytes | Bad effect {io}\n\nfn f<'a, T>(values: &'a List<T>, out: &mut List<U8>) -> Int effect {io} requires values.len > 0 {\n    let mut total = 0\n    for value in values {\n        total = total + 1\n    }\n    match total {\n        0 => 0\n        _ => 1\n    }\n}\n\nexample \"works\" {\n    std::assert(f(&l, &o) == 0)\n}\n\ninstruction be_careful for [f] {\n    \"Check the length first.\"\n}\n",
        );

        assert_eq!(text, again);
    }

    #[test]
    fn a_pattern_names_a_case_by_the_path_that_declares_it() {
        let source = "module a\n\nfn f() -> Int {\n    match p {\n        std::IoError => 0\n        a::b::Missing => 1\n    }\n}\n";
        let text = printed(source);

        assert!(text.contains("        std::IoError => 0\n"), "{text}");
        assert!(text.contains("        a::b::Missing => 1\n"), "{text}");
        assert_eq!(text, printed(&text), "a path prints as written, once");
    }

    #[test]
    fn a_literal_pattern_prints_the_value_it_matches() {
        let pattern = Pattern::Lit(Lit::Int(7));
        assert_eq!(pattern_text(&pattern), "7");
        assert_eq!(pattern_text(&Pattern::Lit(Lit::Bool(true))), "true");
        assert_eq!(pattern_text(&Pattern::Wild), "_");
    }
}
