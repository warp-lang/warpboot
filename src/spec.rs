//! The specification commit this compiler implements against.
//!
//! [How the repositories work] §3 requires a pin: one line, the SHA. CI checks
//! out `warp` at that commit and runs the corpus against it, so a stale pin
//! fails a build rather than passing quietly.
//!
//! [How the repositories work]: https://github.com/warp-lang/warp/blob/main/docs/repositories.md

/// The contents of `SPEC.lock`, without surrounding whitespace.
pub const PINNED_COMMIT: &str = include_str!("../SPEC.lock");

/// The pinned commit, trimmed to the SHA itself.
pub fn pinned_commit() -> &'static str {
    PINNED_COMMIT.trim()
}

/// Whether a string is a full, lowercase, hexadecimal object name.
pub fn is_commit(sha: &str) -> bool {
    sha.len() == 40
        && sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_lock_pins_one_lowercase_commit() {
        let pin = pinned_commit();
        assert!(is_commit(pin), "SPEC.lock holds {pin:?}, not a commit");
        assert_eq!(PINNED_COMMIT.trim(), PINNED_COMMIT.trim_end());
    }
}
