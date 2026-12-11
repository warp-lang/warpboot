//! `rename`: the name the item is called by, and nothing else (decision 0010).
//!
//! The item keeps its ID and its birth, the record's `name` is rewritten, and the
//! digest and the revision move because `name` is a key of the canonical node
//! ([identity.md] §5, [decision 0011]). A name another item of the same kind
//! already has in its module is `WARP-E0505` — the code a `new` gets for the same
//! condition.
//!
//! [decision 0010]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0010-a-rename-and-a-deletion-are-edits-of-their-own.md
//! [decision 0011]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0011-the-digest-covers-the-whole-node.md
//! [identity.md]: https://github.com/warp-lang/warp/blob/main/docs/identity.md

use crate::identity::{self, Kind};

use super::state::State;
use super::{MALFORMED_SUBTREE, NAME_IN_USE, Rejection};

impl State {
    /// `rename`: the item is given `name`, and its record says so.
    pub(crate) fn rename(
        &mut self,
        index: usize,
        module: usize,
        at: usize,
        name: &str,
    ) -> Result<Option<String>, Rejection> {
        let (id, item) = self.item_at(module, at);
        let kind = Kind::of(&item);
        let refuse = |code, template| Rejection {
            edit: index,
            code,
            template,
            item: Some(id.clone()),
            current: Some(crate::canonical::item(&item)),
            related: Vec::new(),
        };

        if !is_name_of(name, kind) {
            // A name that is not an identifier of the kind is not an edit this
            // compiler can make, and no `5xxx` code covers it (warp#141).
            return Err(refuse(MALFORMED_SUBTREE, "malformed-subtree"));
        }

        let taken = self.modules[module]
            .items
            .iter()
            .enumerate()
            .any(|(other, item)| {
                other != at && item.item.name() == name && Kind::of(&item.item) == kind
            });
        if taken {
            return Err(refuse(NAME_IN_USE, "name-in-use"));
        }

        let entry = &mut self.modules[module].items[at];
        entry.item.set_name(name);
        entry.record.name = name.to_owned();
        entry.rewritten = true;
        let digest = identity::item_digest(&entry.item);
        entry.digest = digest.clone();
        self.modules[module].changed = true;
        Ok(Some(digest))
    }
}

/// Whether `name` is an identifier of the item's kind (§1's two token shapes).
fn is_name_of(name: &str, kind: Kind) -> bool {
    let mut characters = name.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    let upper = matches!(kind, Kind::Type | Kind::Error);
    if !first.is_ascii_alphabetic() || first.is_ascii_uppercase() != upper {
        return false;
    }
    characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}
