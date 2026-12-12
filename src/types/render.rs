//! [types.md] §9: a type has one string form, and this is it.
//!
//! The form is part of the contract rather than a prettiness choice, because
//! `types.expected` and `types.found` carry it and the parity rule compares the
//! two implementations' strings exactly ([contract §6]). [`Type::render`] is the
//! only rendering in this crate: there is no `Display` and no second method,
//! because a second output is a second form.
//!
//! What §9 fixes, and how this file reads it:
//!
//! - A primitive or a declared type is its name, and a declared type whose name
//!   is not unique from the reporting item keeps its module path:
//!   `header::Header`. There is no `use` and no re-export (§10), so a type
//!   another module declares is written by its full path from the item that
//!   reports it; the bare name would name nothing or a type of the reporting
//!   module's own. `from` is the reporting item's module path, which is why
//!   rendering needs it and the type alone does not.
//! - A reference prints `&` and `&mut ` and no lifetime: §9 erases it.
//! - A tuple prints its members separated by `, `, a one-member tuple keeps its
//!   trailing comma — `(U32,)` — and `()` is the unit type.
//! - A function value prints `fn(A) -> R`, and a union prints its arms
//!   separated by ` | `, so a fallible function's type is
//!   `fn(&Bytes) -> Header | BadMagic`.
//! - A generic instantiation prints its arguments separated by `, `:
//!   `List<Token>`, `Map<String, U32>`.
//!
//! Two things the table does not show are needed for the string to keep one
//! meaning. Parentheses keep it reading back as the same type: a `fn` type or a
//! union in a tuple member, a generic argument, a reference's referent, or a
//! union's arm is parenthesized, which is the printer's rule too ([grammar.md]
//! §8, R1's one spelling). Spaces are the spelling's own — `&mut `, ` -> `,
//! ` | `, and the one after `, ` — and nothing else inserts one; §9's sentence
//! "inserts no spaces except after a `,`" is about inserted spacing, since its
//! own table writes ` -> ` and ` | `.
//!
//! Not here: any qualification beyond the reporting item's module, and any
//! rendering of a lifetime or an effect (§9 excludes both).
//!
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
//! [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md

use super::Type;

impl Type {
    /// §9's rendering, from an item in module `from`.
    ///
    /// `from` is the reporting item's module path, segment by segment, which is
    /// what decides whether a declared type's name is unique enough to stand
    /// bare. It is the only input the rendering takes beyond the type: a
    /// lifetime and an effect are not in the string, and nothing else is a
    /// formatting choice.
    pub fn render(&self, from: &[String]) -> String {
        let mut text = String::new();
        self.write(&mut text, from);
        text
    }

    /// Appends this type's rendering.
    fn write(&self, text: &mut String, from: &[String]) {
        match self {
            Type::Prim(prim) => text.push_str(prim.name()),
            Type::Param(name) => text.push_str(name),
            Type::Named { module, name, args } => {
                if module.as_slice() != from {
                    for segment in module {
                        text.push_str(segment);
                        text.push_str("::");
                    }
                }
                text.push_str(name);
                if !args.is_empty() {
                    text.push('<');
                    list(text, args, from);
                    text.push('>');
                }
            }
            Type::Ref { ty, .. } => {
                text.push('&');
                ty.write_nested(text, from);
            }
            Type::RefMut { ty, .. } => {
                text.push_str("&mut ");
                ty.write_nested(text, from);
            }
            Type::Tuple(items) => {
                text.push('(');
                list(text, items, from);
                if items.len() == 1 {
                    text.push(',');
                }
                text.push(')');
            }
            Type::Unit => text.push_str("()"),
            Type::Fn { params, returns } => {
                text.push_str("fn(");
                list_plain(text, params, from);
                text.push_str(") -> ");
                returns.write(text, from);
            }
            Type::Union(arms) => {
                for (at, arm) in arms.iter().enumerate() {
                    if at > 0 {
                        text.push_str(" | ");
                    }
                    arm.write_nested(text, from);
                }
            }
            Type::List(item) => {
                text.push_str("List<");
                item.write_nested(text, from);
                text.push('>');
            }
            Type::Map(key, value) => {
                text.push_str("Map<");
                key.write_nested(text, from);
                text.push_str(", ");
                value.write_nested(text, from);
                text.push('>');
            }
        }
    }

    /// Appends this type where a neighbouring token would eat it: a `fn` type's
    /// return would run into the next arm or member, and a `|` would read as one
    /// more union arm.
    fn write_nested(&self, text: &mut String, from: &[String]) {
        match self {
            Type::Fn { .. } | Type::Union(_) => {
                text.push('(');
                self.write(text, from);
                text.push(')');
            }
            other => other.write(text, from),
        }
    }
}

/// Appends types separated by `, `, each in a position a neighbour could eat.
fn list(text: &mut String, items: &[Type], from: &[String]) {
    for (at, item) in items.iter().enumerate() {
        if at > 0 {
            text.push_str(", ");
        }
        item.write_nested(text, from);
    }
}

/// Appends types separated by `, `, unparenthesized: a `fn` type's parameters
/// are inside its own parentheses, which already end the types.
fn list_plain(text: &mut String, items: &[Type], from: &[String]) {
    for (at, item) in items.iter().enumerate() {
        if at > 0 {
            text.push_str(", ");
        }
        item.write(text, from);
    }
}
