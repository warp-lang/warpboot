//! A machine-applicable repair ([contract §6]).
//!
//! A fix is a title and the edits that make the diagnostic stop firing: applying
//! every edit, against the revision the diagnostic was reported on, produces a
//! tree for which that diagnostic no longer fires. A fix that cannot be
//! guaranteed is not offered, which is why a file-level diagnostic carries none
//! — the replacement language addresses items, and a file that failed before it
//! became items has none.
//!
//! The edits are [§4]'s item edits without an `expect`: the revision the fix is
//! applied to is the one the diagnostic was reported on, so an expectation would
//! restate it. `replace` and `append` carry a canonical subtree, and it is
//! decoded against the item before it is written — a subtree that does not
//! re-parse is a bug in the fix, not something a client should discover
//! ([`WARP-E0504`]), and a part the kind does not have is refused the same way
//! it is when a patch is applied ([`WARP-E0503`]).
//!
//! `rename` carries the new name and nothing else, per [decision 0010]. It is
//! not decoded here: whether a name is an identifier of its kind and whether it
//! is already taken are decided when the fix's edit is applied, by the same code
//! that refuses a client's rename.
//!
//! [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [§4]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [decision 0010]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0010-a-rename-and-a-deletion-are-edits-of-their-own.md
//! [`WARP-E0504`]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [`WARP-E0503`]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md

use serde_json::{Value, json};

use crate::decode::{self, Failure, Part};
use crate::tree::Item;

/// One repair, offered as the edits that make it work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    /// What the repair does, in the words a client shows a person.
    title: String,
    /// The edits, in the order they are applied.
    edits: Vec<Edit>,
}

/// One edit of a fix: [§4]'s item edit, with no `expect`.
///
/// [§4]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// `{"item", "replace", "with"}`: one part replaced by a canonical subtree.
    Replace {
        /// The item edited.
        item: String,
        /// The part replaced.
        part: Part,
        /// The canonical node it is replaced with.
        with: Value,
    },
    /// `{"item", "replace": "examples", "append"}`.
    Append {
        /// The item edited.
        item: String,
        /// The examples added to the end of its own.
        with: Value,
    },
    /// `{"item", "rename"}`: the name the item is given, and nothing else.
    Rename {
        /// The item renamed.
        item: String,
        /// The name it is given.
        name: String,
    },
}

impl Fix {
    /// A repair with the title a client shows, and no edits yet.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            edits: Vec::new(),
        }
    }

    /// Adds `{"item", "replace", "with"}`, refusing a subtree the item cannot
    /// take.
    pub fn replace(
        mut self,
        item: impl Into<String>,
        current: &Item,
        part: Part,
        with: Value,
    ) -> Result<Self, Failure> {
        decode::replace(current, part, &with)?;
        self.edits.push(Edit::Replace {
            item: item.into(),
            part,
            with,
        });
        Ok(self)
    }

    /// Adds `{"item", "replace": "examples", "append"}`, refusing examples the
    /// item cannot take.
    pub fn append(
        mut self,
        item: impl Into<String>,
        current: &Item,
        with: Value,
    ) -> Result<Self, Failure> {
        decode::append(current, &with)?;
        self.edits.push(Edit::Append {
            item: item.into(),
            with,
        });
        Ok(self)
    }

    /// Adds `{"item", "rename"}`, which carries the new name alone.
    pub fn rename(mut self, item: impl Into<String>, name: impl Into<String>) -> Self {
        self.edits.push(Edit::Rename {
            item: item.into(),
            name: name.into(),
        });
        self
    }

    /// The edits, in the order they are applied.
    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    /// The object a client reads: `{ "title", "edits" }` (§6).
    pub fn to_json(&self) -> Value {
        json!({
            "title": self.title,
            "edits": self.edits.iter().map(Edit::to_json).collect::<Vec<Value>>(),
        })
    }
}

impl Edit {
    /// The object a client reads, in [§4]'s shape.
    ///
    /// [§4]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
    pub fn to_json(&self) -> Value {
        match self {
            Self::Replace { item, part, with } => json!({
                "item": item,
                "replace": part.name(),
                "with": with,
            }),
            Self::Append { item, with } => json!({
                "item": item,
                "replace": Part::Examples.name(),
                "append": with,
            }),
            Self::Rename { item, name } => json!({ "item": item, "rename": name }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "w1:7k3q9r2mx8tb0c4vdh5n6s1pa";

    /// The one item of `source`, with the diagnostics it must not have.
    fn parsed(source: &str) -> Item {
        let (tokens, lexical) = crate::lexer::lex("a.warp", source);
        assert!(lexical.is_empty(), "{lexical:?}");
        let (file, diagnostics) = crate::parser::parse("a.warp", source, &tokens);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        file.items.into_iter().next().expect("the source item")
    }

    /// The item as the wire writes it, which is where a subtree comes from.
    fn canonical(item: &Item) -> Value {
        serde_json::from_str(&crate::canonical::item(item)).expect("an item object")
    }

    const FUNCTION: &str = "module a\n\nfn main() -> Unit {\n    let x = 1\n}\n";

    #[test]
    fn a_replace_edit_carries_the_canonical_subtree_it_was_given() {
        let item = parsed(FUNCTION);
        let body = canonical(&item)["body"].clone();

        let fix = Fix::new("Give the body a statement")
            .replace(ID, &item, Part::Body, body.clone())
            .expect("the item's own body decodes");

        assert_eq!(
            fix.to_json(),
            json!({
                "title": "Give the body a statement",
                "edits": [{ "item": ID, "replace": "body", "with": body }],
            })
        );
    }

    #[test]
    fn a_subtree_that_does_not_decode_is_refused() {
        let item = parsed(FUNCTION);

        let refused = Fix::new("Give the body a statement").replace(
            ID,
            &item,
            Part::Body,
            json!({ "statements": "none" }),
        );

        let failure = refused.expect_err("a body that is not a block is refused");
        assert_eq!(failure.code, decode::MALFORMED);
        assert!(
            failure.message.contains("item.body.statements"),
            "{}",
            failure.message
        );
    }

    #[test]
    fn a_part_the_kind_does_not_have_is_refused() {
        let item = parsed("module a\n\nprimitive fn abs(x: Int) -> Int\n");

        let refused = Fix::new("Give the body a statement").replace(
            ID,
            &item,
            Part::Body,
            json!({ "statements": [], "trailing": null }),
        );

        let failure = refused.expect_err("a primitive has no body");
        assert_eq!(failure.code, decode::NOT_REPLACEABLE);
    }

    #[test]
    fn an_append_edit_replaces_examples_and_adds_to_them() {
        let item = parsed(FUNCTION);

        let fix = Fix::new("Add an example")
            .append(ID, &item, json!([]))
            .expect("an empty list of examples decodes");

        assert_eq!(
            fix.to_json(),
            json!({
                "title": "Add an example",
                "edits": [{ "item": ID, "replace": "examples", "append": [] }],
            })
        );
    }

    #[test]
    fn a_rename_edit_carries_the_new_name_alone() {
        let fix = Fix::new("Rename to `validate_header`").rename(ID, "validate_header");

        assert_eq!(
            fix.to_json(),
            json!({
                "title": "Rename to `validate_header`",
                "edits": [{ "item": ID, "rename": "validate_header" }],
            })
        );
    }
}
