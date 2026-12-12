//! What a call's effects must be: a subset of the ones its item declares
//! ([model.md] §9).
//!
//! §9 says effects are declared and not inferred, that a function's body may call
//! only functions whose declared effects are a subset of its own, and that
//! omitting one the body performs is `WARP-E0132 effect-not-declared` with a fix
//! that adds it; over-declaring is allowed and never reported. [Decision 0020]
//! adds that the entry point is checked like any other function, so `main` is
//! judged here with no exemption — what is unconstrained about it is the set it
//! declares, not whether its calls must be within that set.
//!
//! **Declared and not inferred is what makes the answer one diagnostic.** The set
//! this compares against is the callee's *signature*, never what its body turns
//! out to call: a body that calls an effect-free function which itself omits an
//! effect is not reported at the outer call, because that function declared
//! nothing and its callers see nothing. The mistake is reported once, in the body
//! that made the call, which is also the only place a fix can be written — a
//! signature edit on the caller.
//!
//! **One diagnostic per effect the call is missing.** `effect` is singular
//! ([diagnostics.md] §3), so a callee declaring `net` and `rand` called by a body
//! declaring neither is two diagnostics, in the order the callee declares them —
//! the order the tree holds them, which needs no rule this module would have to
//! invent. Each carries its own fix, and each fix adds only its own tag, so
//! applying one stops one diagnostic and leaves the other firing, which is what
//! [contract §6] asks of a fix. The two share an item, a span, and a code, which
//! `corpus.md` §4's sort key does not order; that gap in the corpus's comparison
//! is [warp#257]'s, filed with this case as its evidence.
//!
//! **Only a callee this module declares is judged.** The resolution here is the
//! one `E0103` uses — a binding in scope, then an item this module declares — so
//! a callee in another module, `std`'s four effectful primitives included, has no
//! effects this module can read and contributes nothing. A callee that names no
//! item contributes nothing either, and that is `WARP-E0102 unresolved-name`'s
//! finding. Reading `std/std.warp` for what it declares is
//! [warpboot#98]; resolution across modules is [warpboot#70], and the effect
//! check that follows from both is [warpboot#146].
//!
//! The span is the call node — the whole `f(x)`, whose callee the diagnostic
//! names — and the node `path` is the one the walk has already been given, so
//! the span and the finding cannot disagree about which call they are about.
//!
//! [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [Decision 0020]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0020-the-entry-point-is-checked-like-any-other-function.md
//! [warp#257]: https://github.com/warp-lang/warp/issues/257
//! [warpboot#70]: https://github.com/warp-lang/warpboot/issues/70
//! [warpboot#98]: https://github.com/warp-lang/warpboot/issues/98
//! [warpboot#146]: https://github.com/warp-lang/warpboot/issues/146

use serde_json::{Map, Value, json};

use crate::decode::Part;
use crate::diagnostic::{Diagnostic, Fix};
use crate::printer::Step;
use crate::tree::{Effect, Expr, Item};

use super::Ctx;

/// `WARP-E0132 effect-not-declared` ([diagnostics.md] §3).
///
/// [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
pub(super) const EFFECT_NOT_DECLARED: &str = "WARP-E0132";
/// The template `WARP-E0132` carries.
pub(super) const EFFECT_TEMPLATE: &str = "effect-not-declared";

/// The keys a `signature` holds for a `fn`, in [§7]'s order.
///
/// [§7]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md
const SIGNATURE: &[&str] = &[
    "public",
    "name",
    "type_params",
    "params",
    "returns",
    "effects",
    "requires",
    "ensures",
];

/// Reports every effect the call at `path` requires and the item does not declare.
pub(super) fn check(ctx: &mut Ctx, callee: &Expr, path: &[Step]) {
    let Some((id, declared)) = ctx
        .callee(callee)
        .map(|(id, effects)| (id.to_owned(), effects.to_vec()))
    else {
        return;
    };

    let missing: Vec<Effect> = declared
        .into_iter()
        .filter(|effect| !ctx.effects.contains(effect))
        .collect();
    if missing.is_empty() {
        return;
    }
    let Some(range) = ctx.printed.span(path) else {
        return;
    };

    let item_id = ctx.id.to_owned();
    let mut diagnostics = Vec::with_capacity(missing.len());
    for effect in missing {
        let diagnostic = Diagnostic::item_with_params(
            EFFECT_NOT_DECLARED,
            EFFECT_TEMPLATE,
            &item_id,
            range.start,
            range.end,
            vec![("effect", name(effect).to_owned()), ("callee", id.clone())],
        );

        diagnostics.push(match declare(&item_id, ctx.item, effect) {
            Some(fix) => diagnostic.with_fix(fix),
            None => diagnostic,
        });
    }

    ctx.diagnostics.extend(diagnostics);
}

/// The word the source writes for an effect: §9's three tags.
fn name(effect: Effect) -> &'static str {
    match effect {
        Effect::Io => "io",
        Effect::Net => "net",
        Effect::Rand => "rand",
    }
}

/// The fix that adds `effect` to `item`'s signature ([diagnostics.md] §3).
///
/// It is one `signature` edit, so the tag lands in the clause §2 puts it in — the
/// return type, then the effect, then the contracts — and every other signature
/// key is carried through unchanged. The tag is appended to the effects the
/// signature already writes rather than sorted into them: the tree holds source
/// order ([grammar.md] §7), and sorting would rewrite a clause the fix was not
/// asked to change.
///
/// [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
fn declare(item_id: &str, item: &Item, effect: Effect) -> Option<Fix> {
    let signature = with_effect(item, effect)?;

    Fix::new(format!("Declare the `{}` effect", name(effect)))
        .replace(item_id, item, Part::Signature, signature)
        .ok()
}

/// `item`'s signature node with `effect` written in it.
fn with_effect(item: &Item, effect: Effect) -> Option<Value> {
    let full: Value = serde_json::from_str(&crate::canonical::item(item)).ok()?;
    let object = full.as_object()?;

    let mut signature = Map::new();
    for key in SIGNATURE {
        let value = if *key == "effects" {
            let mut effects = object.get(*key)?.as_array()?.clone();
            effects.push(json!(name(effect)));
            Value::Array(effects)
        } else {
            object.get(*key)?.clone()
        };
        signature.insert((*key).to_owned(), value);
    }

    Some(Value::Object(signature))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use crate::decode;
    use crate::diagnostic::Edit;
    use crate::package::{Assigned, Package};
    use crate::printer;

    use super::super::{Index, check};
    use super::*;

    /// A throwaway package under the system temp directory.
    struct Tree {
        root: PathBuf,
    }

    impl Tree {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "warpboot-effects-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("the temp root is writable");
            Self { root }
        }

        fn write(&self, relative: &str, contents: &str) {
            let path = self.root.join(relative);
            fs::write(path, contents).expect("the file is writable");
        }

        fn package(&self) -> Package {
            Package::read(&self.root).expect("the package reads")
        }

        /// The item `name` declares, with the ID the package gives it.
        fn item(&self, name: &str) -> Assigned {
            self.package()
                .modules()
                .iter()
                .flat_map(|module| module.items.iter())
                .find(|assigned| assigned.item.name() == name)
                .unwrap_or_else(|| panic!("the package declares `{name}`"))
                .clone()
        }

        /// Every item diagnostic the package's items produce.
        fn found(&self) -> Vec<Diagnostic> {
            let package = self.package();
            package
                .modules()
                .iter()
                .flat_map(|module| {
                    let index = Index::of(module);
                    module
                        .items
                        .iter()
                        .flat_map(move |assigned| check(&index, assigned))
                })
                .collect()
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    const READ: &str = "module a\n\nprimitive fn read(path: &String) -> Bytes effect {io}\n\nfn load(path: &String) -> Bytes {\n    read(path)\n}\n";

    #[test]
    fn a_call_whose_effect_is_not_declared_is_refused() {
        let tree = Tree::new("direct");
        tree.write("a.warp", READ);

        let found = tree.found();
        assert_eq!(found.len(), 1, "{found:?}");
        let diagnostic = &found[0];
        assert_eq!(diagnostic.code, EFFECT_NOT_DECLARED);
        assert_eq!(diagnostic.template, EFFECT_TEMPLATE);
        assert_eq!(
            diagnostic.span.item_id(),
            Some(tree.item("load").id.as_str())
        );
        assert_eq!(
            diagnostic.params,
            vec![
                ("effect", "io".to_owned()),
                ("callee", tree.item("read").id)
            ]
        );

        let printed = printer::item_with_spans(&tree.item("load").item);
        assert_eq!(
            &printed.text()[diagnostic.span.from()..diagnostic.span.to()],
            "read(path)",
            "the span is the call, not the item"
        );
    }

    #[test]
    fn over_declaring_is_accepted() {
        let tree = Tree::new("over");
        tree.write(
            "a.warp",
            "module a\n\nprimitive fn read(path: &String) -> Bytes effect {io}\n\nfn load(path: &String) -> Bytes effect {io, net, rand} {\n    read(path)\n}\n",
        );

        let found = tree.found();
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn the_call_that_omits_the_effect_is_the_one_reported() {
        let tree = Tree::new("transitive");
        tree.write(
            "a.warp",
            "module a\n\nprimitive fn read(path: &String) -> Bytes effect {io}\n\nfn inner(path: &String) -> Bytes {\n    read(path)\n}\n\nfn outer(path: &String) -> Bytes {\n    inner(path)\n}\n",
        );

        let found = tree.found();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(
            found[0].span.item_id(),
            Some(tree.item("inner").id.as_str()),
            "the callee declared nothing, so its caller is within its own set"
        );
    }

    #[test]
    fn each_effect_the_call_is_missing_is_its_own_diagnostic() {
        let tree = Tree::new("several");
        tree.write(
            "a.warp",
            "module a\n\nprimitive fn fetch(url: &String) -> Bytes effect {net, rand}\n\nfn get(url: &String) -> Bytes {\n    fetch(url)\n}\n",
        );

        let found = tree.found();
        assert_eq!(found.len(), 2, "{found:?}");
        let effects: Vec<&str> = found
            .iter()
            .map(|diagnostic| diagnostic.params[0].1.as_str())
            .collect();
        assert_eq!(
            effects,
            ["net", "rand"],
            "in the order the callee writes them"
        );
        assert_eq!(found[0].span, found[1].span);
        assert_eq!(found[0].params[1], found[1].params[1]);
    }

    #[test]
    fn two_calls_are_two_findings() {
        let tree = Tree::new("two-calls");
        tree.write(
            "a.warp",
            "module a\n\nprimitive fn echo(path: &String) -> &String effect {io}\n\nprimitive fn read(path: &String) -> Bytes effect {io}\n\nfn load(path: &String) -> Bytes {\n    read(echo(path))\n}\n",
        );

        let found = tree.found();
        assert_eq!(found.len(), 2, "{found:?}");
        assert_ne!(found[0].span.from(), found[1].span.from());
    }

    #[test]
    fn the_entry_point_is_checked_like_any_other_function() {
        let tree = Tree::new("entry-point");
        tree.write(
            "a.warp",
            "module a\n\nprimitive fn read(path: &String) -> Bytes effect {io}\n\nfn main(args: &List<String>) -> Int {\n    let bytes = read(&\"a\")\n    0\n}\n",
        );

        let found = tree.found();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].span.item_id(), Some(tree.item("main").id.as_str()));
    }

    #[test]
    fn a_callee_this_module_does_not_declare_contributes_nothing() {
        let tree = Tree::new("other-module");
        tree.write(
            "a.warp",
            "module a\n\nfn load(path: &String) -> Bytes {\n    b::read(path)\n}\n",
        );
        tree.write(
            "b.warp",
            "module b\n\npub primitive fn read(path: &String) -> Bytes effect {io}\n",
        );

        assert!(tree.found().is_empty());
    }

    #[test]
    fn a_call_through_a_binding_contributes_nothing() {
        let tree = Tree::new("binding");
        tree.write(
            "a.warp",
            "module a\n\nprimitive fn read(path: &String) -> Bytes effect {io}\n\nfn load(path: &String) -> Bytes {\n    let reader = read\n    reader(path)\n}\n",
        );

        assert!(tree.found().is_empty());
    }

    #[test]
    fn the_fix_declares_the_effect_and_stops_the_code_firing() {
        let tree = Tree::new("fix");
        tree.write("a.warp", READ);

        let found = tree.found();
        let diagnostic = &found[0];
        assert_eq!(diagnostic.fix.len(), 1);
        let fix = &diagnostic.fix[0];
        assert_eq!(fix.to_json()["title"], "Declare the `io` effect");

        let Edit::Replace { item, part, with } = &fix.edits()[0] else {
            panic!("a signature edit: {:?}", fix.edits()[0]);
        };
        assert_eq!(*part, Part::Signature);
        assert_eq!(Some(item.as_str()), diagnostic.span.item_id());
        assert_eq!(with["effects"], json!(["io"]));

        let assigned = tree.item("load");
        let fixed = decode::replace(&assigned.item, *part, with).expect("the subtree decodes");
        let mut text = String::new();
        printer::item_text(&mut text, &fixed);
        assert!(text.contains("-> Bytes effect {io} {"), "{text}");

        let package = tree.package();
        let after = check(
            &Index::of(&package.modules()[0]),
            &Assigned {
                item: fixed,
                ..assigned
            },
        );
        assert!(after.is_empty(), "the fix stops the code: {after:?}");
    }
}
