//! The diagnostic object, as [the contract's §6] defines it.
//!
//! A diagnostic is an object, not a sentence: a stable code, a span, a template
//! name with parameters rather than prose, and — where one can be promised — a
//! machine-applicable fix. This module builds the object; the codes themselves
//! are catalogued in [diagnostics.md].
//!
//! [the contract's §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md

use serde_json::{Value, json};

/// Where a diagnostic's documentation page lives ([diagnostics.md] §6).
///
/// [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
const DOCS: &str = "https://github.com/warp-lang/warp/blob/main/docs/diagnostics/";

/// One finding about one place in one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// The catalogued code, `WARP-E0009` and so on.
    pub code: &'static str,
    /// The template name the code carries, never a rendered sentence.
    pub template: &'static str,
    /// The file the diagnostic is about, as a path from the package root.
    pub file: String,
    /// The first byte of the span.
    pub from: usize,
    /// One past the last byte of the span.
    pub to: usize,
    /// The template's parameters, in the order the template names them.
    pub params: Vec<(&'static str, String)>,
}

impl Diagnostic {
    /// A diagnostic about a file, before any item exists.
    pub fn in_file(
        code: &'static str,
        template: &'static str,
        file: impl Into<String>,
        from: usize,
        to: usize,
    ) -> Self {
        Self {
            code,
            template,
            file: file.into(),
            from,
            to,
            params: Vec::new(),
        }
    }

    /// A diagnostic that carries what its template needs to say what happened.
    pub fn with_params(
        code: &'static str,
        template: &'static str,
        file: impl Into<String>,
        from: usize,
        to: usize,
        params: Vec<(&'static str, String)>,
    ) -> Self {
        Self {
            code,
            template,
            file: file.into(),
            from,
            to,
            params,
        }
    }

    /// The same diagnostic, with its span moved by `base` bytes.
    ///
    /// A string's interpolation is lexed as text of its own, so what comes back
    /// is measured from the start of that text rather than from the file.
    pub fn shifted(&self, base: usize) -> Self {
        let mut shifted = self.clone();
        shifted.from += base;
        shifted.to += base;
        shifted
    }

    /// The object a client reads (contract §6, contract 2.x).
    ///
    /// The span names the file rather than an item, so there is no `item` field
    /// and no `fix`: a fix addresses an item's text, and a file that failed
    /// before it became items has none ([decision 0005]).
    ///
    /// [decision 0005]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0005-a-span-names-an-item-or-a-file.md
    pub fn to_json(&self) -> Value {
        json!({
            "code": self.code,
            "severity": "error",
            "span": { "file": self.file, "from": self.from, "to": self.to },
            "message": {
                "template": self.template,
                "params": serde_json::Map::from_iter(
                    self.params
                        .iter()
                        .map(|(name, value)| ((*name).to_owned(), Value::String(value.clone()))),
                ),
            },
            "docs": format!("{DOCS}{}.md", self.code),
            "related": [],
        })
    }

    /// The one line a person reads when a client did not ask for JSON.
    pub fn to_line(&self) -> String {
        format!(
            "{}:{}..{}: {} {}",
            self.file, self.from, self.to, self.code, self.template
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_object_has_no_item_and_no_fix() {
        let diagnostic = Diagnostic::in_file("WARP-E0011", "missing-final-newline", "a.warp", 4, 4);
        let object = diagnostic.to_json();

        assert_eq!(object["code"], "WARP-E0011");
        assert_eq!(object["severity"], "error");
        assert_eq!(object["span"]["file"], "a.warp");
        assert_eq!(object["span"]["from"], 4);
        assert_eq!(object["message"]["template"], "missing-final-newline");
        assert!(object.get("item").is_none(), "{object}");
        assert!(object.get("fix").is_none(), "{object}");
        assert_eq!(
            object["docs"],
            "https://github.com/warp-lang/warp/blob/main/docs/diagnostics/WARP-E0011.md"
        );
    }
}
