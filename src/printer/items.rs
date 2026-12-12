//! §2: the item kinds — function, type, error, constant, primitive, instruction,
//! skill — and what a signature writes: type parameters, parameters, an effect
//! clause, a field, a variant, and the `example` blocks an item carries.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::expressions::expr;
use super::indent;
use super::remarks::remark_on_first_line;
use super::statements::block;
use super::strings::text_literal;
use super::types::ty;
use super::{Printed, Step};
use crate::tree::{Effect, Field, Item, Param, TypeParam, Variant};

/// Writes one item and the examples bound to it.
pub(super) fn item(out: &mut Printed, item: &Item) {
    for line in item.doc() {
        out.write("//");
        if !line.is_empty() {
            out.write(" ");
            out.write(line);
        }
        out.write("\n");
    }

    let text = match item {
        Item::Fn(function) => {
            let mut text = Printed::new();
            if function.public {
                text.write("pub ");
            }
            text.write("fn ");
            text.write(&function.name);
            type_params(&mut text, &function.type_params);
            text.write("(");
            params(&mut text, &function.params);
            text.write(") -> ");
            text.field("returns", ty(&function.returns));
            effect_clause(&mut text, &function.effects);
            if let Some(condition) = &function.requires {
                text.write(" requires ");
                text.field("requires", expr(condition, 0));
            }
            if let Some(condition) = &function.ensures {
                text.write(" ensures ");
                text.field("ensures", expr(condition, 0));
            }
            text.write(" ");
            text.field("body", block(&function.body, 0));
            let mut text = remark_on_first_line(text, &function.remark);
            text.write("\n");
            text
        }
        Item::Primitive(function) => {
            let mut text = Printed::new();
            if function.public {
                text.write("pub ");
            }
            text.write("primitive fn ");
            text.write(&function.name);
            type_params(&mut text, &function.type_params);
            text.write("(");
            params(&mut text, &function.params);
            text.write(") -> ");
            text.field("returns", ty(&function.returns));
            effect_clause(&mut text, &function.effects);
            if let Some(remark) = &function.remark {
                text.write(" // ");
                text.write(remark);
            }
            text.write("\n");
            text
        }
        Item::Type(value) => {
            let mut text = Printed::new();
            if value.public {
                text.write("pub ");
            }
            text.write("type ");
            text.write(&value.name);
            type_params(&mut text, &value.type_params);
            text.write(" {");
            if let Some(remark) = &value.remark {
                text.write(" // ");
                text.write(remark);
            }
            text.write("\n");
            for (at, field) in value.fields.iter().enumerate() {
                text.write(&indent(1));
                text.at(&[Step::field("fields"), Step::index(at)], field_text(field));
                text.write("\n");
            }
            for (at, variant) in value.variants.iter().enumerate() {
                text.write(&indent(1));
                text.at(
                    &[Step::field("variants"), Step::index(at)],
                    variant_text(variant),
                );
                text.write("\n");
            }
            text.write("}");
            if let Some(remark) = &value.close_remark {
                text.write(" // ");
                text.write(remark);
            }
            text.write("\n");
            text
        }
        Item::Error(value) => {
            let mut text = Printed::new();
            if value.public {
                text.write("pub ");
            }
            text.write("error ");
            text.write(&value.name);
            if value.fields.is_empty() {
                if let Some(remark) = &value.remark {
                    text.write(" // ");
                    text.write(remark);
                }
                text.write("\n");
            } else {
                if let Some(remark) = &value.remark {
                    text.write(" // ");
                    text.write(remark);
                }
                text.write(" {\n");
                for (at, field) in value.fields.iter().enumerate() {
                    text.write(&indent(1));
                    text.at(&[Step::field("fields"), Step::index(at)], field_text(field));
                    text.write("\n");
                }
                text.write("}\n");
            }
            text
        }
        Item::Const(value) => {
            let mut text = Printed::new();
            if value.public {
                text.write("pub ");
            }
            text.write("const ");
            text.write(&value.name);
            text.write(": ");
            text.field("ty", ty(&value.ty));
            text.write(" = ");
            text.field("value", expr(&value.value, 0));
            if let Some(remark) = &value.remark {
                text.write(" // ");
                text.write(remark);
            }
            text.write("\n");
            text
        }
        Item::Instruction(value) => {
            let mut text = Printed::new();
            text.write("instruction ");
            text.write(&value.name);
            if !value.items.is_empty() {
                text.write(" for [");
                text.write(&value.items.join(", "));
                text.write("]");
            }
            if let Some(remark) = &value.remark {
                text.write(" // ");
                text.write(remark);
            }
            text.write(" {\n");
            text.write(&indent(1));
            text.at(&[], text_literal(&value.text));
            text.write("\n");
            text.write("}");
            if let Some(remark) = &value.close_remark {
                text.write(" // ");
                text.write(remark);
            }
            text.write("\n");
            text
        }
        Item::Skill(value) => {
            let mut text = Printed::new();
            text.write("skill ");
            text.write(&value.name);
            text.write(" for [");
            text.write(&value.items.join(", "));
            text.write("]");
            if let Some(remark) = &value.remark {
                text.write(" // ");
                text.write(remark);
            }
            text.write(" {\n");
            text.write(&indent(1));
            text.at(&[], text_literal(&value.text));
            text.write("\n");
            text.write("}");
            if let Some(remark) = &value.close_remark {
                text.write(" // ");
                text.write(remark);
            }
            text.write("\n");
            text
        }
    };

    out.at(&[], text);

    for (at, example) in item.examples().iter().enumerate() {
        let mut text = Printed::new();
        text.write("example ");
        text.at(&[], text_literal(&example.name));
        text.write(" ");
        text.field("body", block(&example.body, 0));
        let text = remark_on_first_line(text, &example.remark).mark();
        out.write("\n");
        out.at(&[Step::field("examples"), Step::index(at)], text);
        out.write("\n");
    }
}

fn type_params(out: &mut Printed, params: &[TypeParam]) {
    if params.is_empty() {
        return;
    }
    out.write("<");
    for (at, param) in params.iter().enumerate() {
        if at > 0 {
            out.write(", ");
        }
        let name = match param {
            TypeParam::Lifetime(name) => name,
            TypeParam::Type(name) => name,
        };
        out.at(
            &[Step::field("type_params"), Step::index(at)],
            Printed::of(name).mark(),
        );
    }
    out.write(">");
}

fn params(out: &mut Printed, params: &[Param]) {
    for (at, param) in params.iter().enumerate() {
        if at > 0 {
            out.write(", ");
        }
        let node = printed_param(param);
        out.at(&[Step::field("params"), Step::index(at)], node);
    }
}

fn printed_param(param: &Param) -> Printed {
    let mut text = Printed::new();
    text.write(&param.name);
    text.write(": ");
    text.field("ty", ty(&param.ty));
    text.mark()
}

fn effect_clause(out: &mut Printed, effects: &[Effect]) {
    if effects.is_empty() {
        return;
    }
    let names: Vec<&str> = effects
        .iter()
        .map(|effect| match effect {
            Effect::Io => "io",
            Effect::Net => "net",
            Effect::Rand => "rand",
        })
        .collect();
    out.write(&format!(" effect {{{}}}", names.join(", ")));
}

fn field_text(field: &Field) -> Printed {
    let mut text = Printed::new();
    text.write(&field.name);
    text.write(": ");
    text.field("ty", ty(&field.ty));
    super::remarks::remark_on_last_line(text, &field.remark).mark()
}

fn variant_text(variant: &Variant) -> Printed {
    let mut text = Printed::new();
    text.write(&variant.name);
    if !variant.fields.is_empty() {
        text.write(" {\n");
        for (at, field) in variant.fields.iter().enumerate() {
            text.write(&indent(2));
            text.at(&[Step::field("fields"), Step::index(at)], field_text(field));
            text.write("\n");
        }
        text.write(&indent(1));
        text.write("}");
    }
    remark_on_first_line(text, &variant.remark).mark()
}
