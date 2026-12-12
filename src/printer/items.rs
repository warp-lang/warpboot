//! §2: the item kinds — function, type, error, constant, primitive, instruction,
//! skill — and what a signature writes: type parameters, parameters, an effect
//! clause, a field, a variant, and the `example` blocks an item carries.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::expressions::expr;
use super::indent;
use super::remarks::{remark_on_first_line, remark_on_last_line};
use super::statements::block;
use super::strings::string_literal;
use super::types::ty;
use crate::tree::{Effect, Field, Item, Param, StringPart, TypeParam, Variant};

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

pub(super) fn type_params(params: &[TypeParam]) -> String {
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

pub(super) fn params(params: &[Param]) -> String {
    params
        .iter()
        .map(|param| format!("{}: {}", param.name, ty(&param.ty)))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn effect_clause(effects: &[Effect]) -> String {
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

pub(super) fn field_text(field: &Field) -> String {
    let text = format!("{}: {}", field.name, ty(&field.ty));
    remark_on_last_line(&text, &field.remark)
}

pub(super) fn variant_text(variant: &Variant) -> String {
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
