//! The fix `E0101` promises: insert a cast ([diagnostics.md] §3, [types.md] §7).
//!
//! §7 gives `as` as the only conversion and fixes which casts exist — `Int` ↔
//! `U32`, `Int` ↔ `F64`, `U32` → `F64`, and none between types that are not
//! numeric — and the catalog's `E0101` row offers "a cast, where the two types
//! are numeric". So the fix is offered exactly where §7's table joins the two
//! types, and where it does not the diagnostic carries no fix rather than one
//! that would not check: a `String` where an `Int` is required is a mismatch with
//! no repair, because no conversion exists to insert.
//!
//! The form the fix writes is a cast whose target is one atom (§7, [grammar.md]
//! §5), wrapping the expression whose type is wrong. It is written against the
//! item's canonical body — the subtree the edit replaces is the body — so the
//! node the walk found is addressed by the path the printer named it with, which
//! is §7's field names and list positions. The subtree is decoded against the
//! item before it is offered ([`Fix::replace`]): a fix that would not re-parse is
//! not a fix, and a path that does not address a node offers nothing at all.
//!
//! What the fix cannot promise is left alone. The target is `types.expected`,
//! which is the type the position required, so the cast is the same one in every
//! position — an argument, a returned value, a `let`'s initializer, a condition
//! (where no `Bool` cast exists, so nothing is offered), and an operand of §7's
//! arithmetic, where the left operand is the type the row requires and the right
//! one is cast to it.
//!
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use serde_json::{Value, json};

use crate::decode::Part;
use crate::diagnostic::Fix;
use crate::printer::Step;
use crate::tree::Ty;
use crate::types::Type;

use super::{Ctx, lower};

/// The cast that makes `found` into `expected`, or nothing when §7 has none.
pub(super) fn fix(ctx: &Ctx, path: &[Step], found: &Type, expected: &Type) -> Option<Fix> {
    if !lower::casts_between(found, expected) {
        return None;
    }
    let target = lower::cast_ty(expected)?;

    let canonical: Value = serde_json::from_str(&crate::canonical::item(ctx.item)).ok()?;
    let mut body = canonical.get("body")?.clone();

    let rest = match path {
        [Step::Field("body"), rest @ ..] => rest,
        _ => return None,
    };

    let mut node = &mut body;
    for step in rest {
        node = match step {
            Step::Field(name) => node.get_mut(*name)?,
            Step::Index(at) => node.get_mut(*at)?,
        };
    }

    let field = ty_json(&target)?;
    let original = node.take();
    *node = json!({ "kind": "cast", "value": original, "ty": field });

    Fix::new(format!(
        "Cast the value to `{}`",
        expected.render(ctx.module())
    ))
    .replace(ctx.id, ctx.item, Part::Body, body)
    .ok()
}

/// A written type, in §7's canonical spelling.
///
/// A cast's target is one atom (§7) and only the numeric primitives are casts,
/// so a type that is not one is not a target and offers no fix.
fn ty_json(value: &Ty) -> Option<Value> {
    match value {
        Ty::Prim(prim) => Some(json!({ "kind": "prim", "name": prim.name() })),
        _ => None,
    }
}
