//! The fix both rows name: `clone(…)` ([model.md] §2, [diagnostics.md] §3).
//!
//! §2 gives `clone(x)` as "a builtin function, not a convention", that deep-copies
//! any movable value, and the catalog names it as the fix for both codes —
//! `E0201` inserts it, `E0202` clones the field. The form is a call whose callee
//! is the one-segment path `clone`, which prints as `clone(x)` ([grammar.md] §7).
//!
//! Which node it replaces is what makes the fix honest, and [contract §6] is the
//! test: "applying every edit in a fix … produces a tree for which that diagnostic
//! no longer fires".
//!
//! - `E0201` reports the use that follows a move, and the edit wraps the *move*.
//!   `let a = s; let b = s` becomes `let a = clone(s); let b = s`, where `s` is
//!   live at the second use because nothing moved it. Wrapping the second use
//!   instead would clone a value that is already gone.
//! - `E0202` reports the field that was moved out, and the edit wraps it: `let a =
//!   clone(s.field)` reads the field and leaves `s` holding one.
//!
//! Both are one `replace` of the item's `body`, addressed by the path the printer
//! named the node with, so the same node path a span was measured from is the one
//! the edit replaces. The subtree is decoded against the item before the fix is
//! offered ([`Fix::replace`]): a fix that would not re-parse is not a fix.
//!
//! [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
//! [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md

use serde_json::{Value, json};

use crate::decode::Part;
use crate::diagnostic::Fix;
use crate::printer::Step;
use crate::tree::Item;

/// The fix that clones the node `path` names, or `None` when `path` addresses no
/// node of the item's body.
pub(super) fn clone(item: &Item, id: &str, path: &[Step]) -> Option<Fix> {
    let rest = match path {
        [Step::Field("body"), rest @ ..] => rest,
        _ => return None,
    };

    let canonical: Value = serde_json::from_str(&crate::canonical::item(item)).ok()?;
    let mut body = canonical.get("body")?.clone();

    let mut at = &mut body;
    for step in rest {
        at = match step {
            Step::Field(name) => at.get_mut(*name)?,
            Step::Index(index) => at.get_mut(*index)?,
        };
    }

    let original = at.take();
    *at = json!({
        "kind": "call",
        "callee": { "kind": "path", "path": ["clone"] },
        "type_args": [],
        "args": [original],
    });

    Fix::new("Clone the value")
        .replace(id, item, Part::Body, body)
        .ok()
}
