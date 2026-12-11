//! A session: one patch ID is one answer (contract §3).
//!
//! "A patch is idempotent under the same `request_id`: a resent patch returns the
//! same result and applies nothing twice." A client that retried because the
//! response was dropped must not end up with two revisions for one edit, so the
//! answer is kept and handed back rather than computed again.
//!
//! Two things §3 does not say, and this says instead of guessing silently:
//!
//! - **The memory lasts as long as the session.** A retry after a restart is a
//!   new patch to this compiler; a lifetime on disk is undecided (warp#143).
//! - **A different patch under an answered `request_id` is refused**, not
//!   answered with the first patch's result. Returning the first result would
//!   tell a client an edit landed that never ran; the refusal names the ID and
//!   the issue that has to decide it (warp#143).
//!
//! A request with no `request_id` has no identity to be resend of, so it is
//! applied whenever it arrives.

use std::io;
use std::path::Path;

use super::{Outcome, Request, apply};

/// The patches one toolchain has answered, by `request_id`.
#[derive(Debug, Default)]
pub struct Session {
    answered: Vec<(String, Request, Outcome)>,
}

impl Session {
    /// A session that has answered nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies `request` through the session, or hands back the answer it was
    /// already given.
    pub fn apply(&mut self, root: &Path, request: &Request) -> io::Result<Outcome> {
        if let Some(id) = &request.request_id {
            if let Some((_, asked, outcome)) =
                self.answered.iter().find(|(answered, _, _)| answered == id)
            {
                if asked == request {
                    return Ok(outcome.clone());
                }
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "`request_id` {id} names a patch this session already answered, and this \
                         is a different one; whether that is an error or the first answer is \
                         undecided (warp#143)"
                    ),
                ));
            }
        }

        let outcome = apply(root, request)?;
        if let Some(id) = &request.request_id {
            self.answered
                .push((id.clone(), request.clone(), outcome.clone()));
        }
        Ok(outcome)
    }

    /// How many patches the session remembers.
    pub fn answered(&self) -> usize {
        self.answered.len()
    }
}
