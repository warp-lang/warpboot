//! The two edits that carry a subtree: `replace` and `append` (contract §4).
//!
//! The node is decoded by [`crate::decode`], which refuses an unknown key, a
//! missing one, a wrong kind of value, and a part the item's kind does not have —
//! `WARP-E0504` and `WARP-E0503`, carried through as the edit's refusal.

use serde_json::Value;

use crate::decode::{self, Part};

use super::Rejection;
use super::state::{State, template_of};

impl State {
    /// `replace`: one part of the item is the node in `with`.
    pub(crate) fn replace_part(
        &mut self,
        index: usize,
        module: usize,
        at: usize,
        part: Part,
        with: &Value,
    ) -> Result<Option<String>, Rejection> {
        let (id, item) = self.item_at(module, at);
        let replaced = decode::replace(&item, part, with).map_err(|failure| Rejection {
            edit: index,
            code: failure.code,
            template: template_of(failure.code),
            item: Some(id),
            current: Some(crate::canonical::item(&item)),
            related: Vec::new(),
        })?;
        Ok(Some(self.put(module, at, replaced)))
    }

    /// `append`: the examples in `with` are added to the end of the item's own.
    pub(crate) fn append(
        &mut self,
        index: usize,
        module: usize,
        at: usize,
        with: &Value,
    ) -> Result<Option<String>, Rejection> {
        let (id, item) = self.item_at(module, at);
        let extended = decode::append(&item, with).map_err(|failure| Rejection {
            edit: index,
            code: failure.code,
            template: template_of(failure.code),
            item: Some(id),
            current: Some(crate::canonical::item(&item)),
            related: Vec::new(),
        })?;
        Ok(Some(self.put(module, at, extended)))
    }
}
