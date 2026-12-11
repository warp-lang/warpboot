//! `delete`: the item stops existing and its ID is spent (decision 0010).
//!
//! The item leaves its module and its record's `retired` is set, so the record
//! stays and the ID is never given to another item (contract §2). The refusal is
//! `WARP-E0507 item-still-referenced`, and it is checked against the state the
//! patch produces: deleting a caller and its callee together is one change, and
//! refusing it would demand an intermediate revision that does not check.
//!
//! [decision 0010]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0010-a-rename-and-a-deletion-are-edits-of-their-own.md

use crate::printer;
use crate::references::{Names, Reference};
use crate::tree::Item;

use super::state::State;
use super::{ITEM_STILL_REFERENCED, Rejection};

impl State {
    /// `delete`: the item leaves its module and its record is retired.
    pub(crate) fn delete(
        &mut self,
        index: usize,
        module: usize,
        at: usize,
    ) -> Result<Option<String>, Rejection> {
        let entry = self.modules[module].items.remove(at);
        let mut record = entry.record;
        record.retired = true;
        self.retired.push((index, record));
        self.modules[module].changed = true;
        Ok(None)
    }

    /// A rejection for every `delete` the produced state still references.
    pub(crate) fn unreferenced(&self, original: &State) -> Vec<Rejection> {
        if self.retired.is_empty() {
            return Vec::new();
        }

        // A name resolves against the package the patch started from — the item
        // being deleted is only still there — and is looked for in the items the
        // patch leaves behind.
        let started_from = original.modules_of();
        let names = Names::new(&started_from);
        let produced = self.modules_of();

        let mut rejections = Vec::new();
        for (index, record) in &self.retired {
            let id = record.id();
            let mut related = Vec::new();
            for (module, items) in &produced {
                for (referring, item) in items {
                    for reference in names.of(module, item) {
                        if reference.item == id {
                            related.push(related_in(referring, item, &reference));
                        }
                    }
                }
            }

            if !related.is_empty() {
                rejections.push(Rejection {
                    edit: *index,
                    code: ITEM_STILL_REFERENCED,
                    template: "item-still-referenced",
                    item: Some(id),
                    current: original.current(&record.id()),
                    related,
                });
            }
        }
        rejections
    }
}

/// Where `referring` names the item `reference` resolves to, in its printed form.
fn related_in(referring: &str, referring_item: &Item, reference: &Reference) -> super::Related {
    let mut text = String::new();
    printer::item_text(&mut text, referring_item);
    let (from, to) = span_of(&text, &reference.spelled);
    super::Related {
        item: referring.to_owned(),
        from,
        to,
    }
}

/// The first whole-word occurrence of `spelled` in `text`, and its end.
fn span_of(text: &str, spelled: &str) -> (usize, usize) {
    let mut from = 0;
    while let Some(at) = text[from..].find(spelled) {
        let start = from + at;
        let end = start + spelled.len();
        let inside = |character: Option<char>| {
            character.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == ':')
        };
        if !inside(text[..start].chars().next_back()) && !inside(text[end..].chars().next()) {
            return (start, end);
        }
        from = end;
    }
    (0, 0)
}
