//! The two types a diagnosis compared: `types.expected` and `types.found`
//! ([contract §6]).
//!
//! `types` appears exactly when a diagnosis compares two types, and a mismatch
//! is that comparison. A diagnosis that could not find what it needed — an
//! unresolved name, a call with the wrong number of arguments — names what it
//! looked for in `message.params` instead, and an effect error names the effect
//! there, because an effect is not part of a type and a type's one rendering
//! never contains one ([model.md] §9).
//!
//! The strings are [types.md] §9's rendering, which is part of the contract
//! because the parity rule compares them exactly: `List<Token>`, `&mut Bytes`,
//! `header::Header` when the name is not unique from the reporting item, and no
//! lifetime or effect anywhere. Rendering a type node is the checker's job —
//! "not unique from the reporting item" is a fact only the scope knows — so
//! this object carries the two strings the way it carries a span's offsets.
//!
//! [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [model.md]: https://github.com/warp-lang/warp/blob/main/docs/model.md
//! [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md

use serde_json::{Value, json};

/// The type a position required, and the type it was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Types {
    /// `types.expected`, rendered as [types.md] §9 renders a type.
    ///
    /// [types.md]: https://github.com/warp-lang/warp/blob/main/docs/types.md
    pub expected: String,
    /// `types.found`, rendered the same way.
    pub found: String,
}

impl Types {
    /// The two types one diagnosis compared.
    pub fn new(expected: impl Into<String>, found: impl Into<String>) -> Self {
        Self {
            expected: expected.into(),
            found: found.into(),
        }
    }

    /// The object a client reads: `{ "expected", "found" }` (§6).
    pub fn to_json(&self) -> Value {
        json!({ "expected": self.expected, "found": self.found })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_object_is_the_two_rendered_types() {
        let types = Types::new("U32", "Int");

        assert_eq!(
            types.to_json(),
            json!({ "expected": "U32", "found": "Int" })
        );
    }
}
