//! §3: the type grammar — `ty` — and the lists of typed names a declaration
//! writes: a type parameter, a parameter, an effect, a field, and a variant.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use serde_json::Value;

use super::{Failure, Node, Res, text};
use crate::tree::{Effect, Field, Param, Prim, Ty, TypeParam, Variant};

pub(super) fn type_param(value: &Value, at: &str) -> Res<TypeParam> {
    let mut node = Node::of(value, at)?;
    let lifetime = node.take("lifetime");
    let named = node.take("type");

    let param = match (lifetime, named) {
        (Some(lifetime), None) => TypeParam::Lifetime(text(lifetime, &node.path("lifetime"))?),
        (None, Some(named)) => TypeParam::Type(text(named, &node.path("type"))?),
        _ => {
            return Err(Failure::malformed(
                at,
                "a type parameter is exactly one of `lifetime` and `type`",
            ));
        }
    };

    node.finish()?;
    Ok(param)
}

pub(super) fn param(value: &Value, at: &str) -> Res<Param> {
    let mut node = Node::of(value, at)?;
    let param = Param {
        name: node.string("name")?,
        ty: node.node("ty", ty)?,
    };
    node.finish()?;
    Ok(param)
}

pub(super) fn effect(value: &Value, at: &str) -> Res<Effect> {
    match text(value, at)?.as_str() {
        "io" => Ok(Effect::Io),
        "net" => Ok(Effect::Net),
        "rand" => Ok(Effect::Rand),
        other => Err(Failure::malformed(
            at,
            format!("`{other}` is not an effect"),
        )),
    }
}

pub(super) fn field(value: &Value, at: &str) -> Res<Field> {
    let mut node = Node::of(value, at)?;
    let field = Field {
        name: node.string("name")?,
        ty: node.node("ty", ty)?,
        remark: node.remark()?,
    };
    node.finish()?;
    Ok(field)
}

pub(super) fn variant(value: &Value, at: &str) -> Res<Variant> {
    let mut node = Node::of(value, at)?;
    let variant = Variant {
        name: node.string("name")?,
        fields: node.list("fields", field)?,
        remark: node.remark()?,
    };
    node.finish()?;
    Ok(variant)
}

pub(super) fn ty(value: &Value, at: &str) -> Res<Ty> {
    let mut node = Node::of(value, at)?;
    let kind = node.kind()?;

    let ty = match kind.as_str() {
        "prim" => {
            let name = node.string("name")?;
            Ty::Prim(Prim::named(&name).ok_or_else(|| {
                Failure::malformed(&node.path("name"), format!("`{name}` is not a primitive"))
            })?)
        }
        "named" => Ty::Named {
            path: node.strings("path")?,
            args: node.list("args", ty)?,
        },
        "ref" => Ty::Ref {
            lifetime: node.opt_string("lifetime")?,
            ty: Box::new(node.node("ty", ty)?),
        },
        "ref_mut" => Ty::RefMut {
            lifetime: node.opt_string("lifetime")?,
            ty: Box::new(node.node("ty", ty)?),
        },
        "tuple" => Ty::Tuple(node.list("items", ty)?),
        "unit" => Ty::Unit,
        "fn" => Ty::Fn {
            params: node.list("params", ty)?,
            returns: Box::new(node.node("returns", ty)?),
        },
        "union" => Ty::Union(node.list("arms", ty)?),
        other => {
            return Err(Failure::malformed(
                &node.path("kind"),
                format!("`{other}` is not a type"),
            ));
        }
    };

    node.finish()?;
    Ok(ty)
}
