//! The diagnostic object, as [the contract's §6] defines it.
//!
//! A diagnostic is an object, not a sentence: a stable code, a span, a template
//! name with parameters rather than prose, the two types a diagnosis compared
//! where it compared two, a machine-applicable fix where one can be promised,
//! and the other locations a reviewer needs. This module builds the object; the
//! codes themselves are catalogued in [diagnostics.md].
//!
//! The span names either a file or an item ([decision 0005]), and the object's
//! `item` is present exactly when the span is an item's — which is why both come
//! from one [`Span`] here rather than from two fields that could disagree.
//!
//! What the object is built as is a JSON `Value`, which is how it reaches a
//! client: `serde_json` writes an object's keys in sorted order, so the wire
//! text is alphabetical rather than in §6's order. That is unchanged from the
//! diagnostics this compiler already emits, and the corpus compares objects, not
//! text; one key order across implementations is a change of its own.
//!
//! [the contract's §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
//! [decision 0005]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0005-a-span-names-an-item-or-a-file.md

mod fix;
mod span;
mod types;

pub use fix::{Edit, Fix};
pub use span::Span;
pub use types::Types;

use serde_json::{Map, Value, json};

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
    /// Where the finding is: a file's offsets, or an item's.
    pub span: Span,
    /// The template's parameters, in the order the template names them.
    pub params: Vec<(&'static str, String)>,
    /// The two types a diagnosis compared, when it compared two (§6).
    pub types: Option<Types>,
    /// The repairs that can be promised, in the order they are offered (§6).
    pub fix: Vec<Fix>,
    /// The other locations a reviewer needs, each with the same span shape (§6).
    pub related: Vec<Span>,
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
        Self::at(code, template, Span::file(file, from, to))
    }

    /// A diagnostic about an item's printed form.
    pub fn in_item(
        code: &'static str,
        template: &'static str,
        item: impl Into<String>,
        from: usize,
        to: usize,
    ) -> Self {
        Self::at(code, template, Span::item(item, from, to))
    }

    /// A diagnostic about a file that carries what its template needs to say
    /// what happened.
    pub fn with_params(
        code: &'static str,
        template: &'static str,
        file: impl Into<String>,
        from: usize,
        to: usize,
        params: Vec<(&'static str, String)>,
    ) -> Self {
        Self::at(code, template, Span::file(file, from, to)).params(params)
    }

    /// A diagnostic about an item that carries its template's parameters.
    pub fn item_with_params(
        code: &'static str,
        template: &'static str,
        item: impl Into<String>,
        from: usize,
        to: usize,
        params: Vec<(&'static str, String)>,
    ) -> Self {
        Self::at(code, template, Span::item(item, from, to)).params(params)
    }

    /// A diagnostic at `span`, with no parameters and no repair yet.
    pub fn at(code: &'static str, template: &'static str, span: Span) -> Self {
        Self {
            code,
            template,
            span,
            params: Vec::new(),
            types: None,
            fix: Vec::new(),
            related: Vec::new(),
        }
    }

    /// The same diagnostic, with its template's parameters.
    pub fn params(mut self, params: Vec<(&'static str, String)>) -> Self {
        self.params = params;
        self
    }

    /// The same diagnostic, recording the two types it compared (§6).
    pub fn types(mut self, expected: impl Into<String>, found: impl Into<String>) -> Self {
        self.types = Some(Types::new(expected, found));
        self
    }

    /// The same diagnostic, offering one more repair.
    pub fn with_fix(mut self, fix: Fix) -> Self {
        self.fix.push(fix);
        self
    }

    /// The same diagnostic, naming another location a reviewer needs.
    pub fn with_related(mut self, span: Span) -> Self {
        self.related.push(span);
        self
    }

    /// The same diagnostic, with its span moved by `base` bytes.
    ///
    /// A string's interpolation is lexed as text of its own, so what comes back
    /// is measured from the start of that text rather than from the file. A
    /// related location is somewhere else by definition, so it is left where it
    /// was.
    pub fn shifted(&self, base: usize) -> Self {
        let mut shifted = self.clone();
        shifted.span = shifted.span.shifted(base);
        shifted
    }

    /// The object a client reads (contract §6).
    ///
    /// `item` is present exactly when the span is an item's, and a file-level
    /// diagnostic carries no `fix`: a fix addresses an item's text, and a file
    /// that failed before it became items has none ([decision 0005]). `types`
    /// and `fix` are present exactly when there is something for them to say, so
    /// a code that compares no types and offers no repair carries neither key;
    /// `related` is always present, empty when there is nothing.
    ///
    /// [decision 0005]: https://github.com/warp-lang/warp/blob/main/docs/decisions/0005-a-span-names-an-item-or-a-file.md
    pub fn to_json(&self) -> Value {
        debug_assert!(
            self.span.item_id().is_some() || !names_an_item(self.code),
            "{} is in a class that names an item, and its span names a file",
            self.code
        );
        debug_assert!(
            self.fix.is_empty() || self.span.item_id().is_some(),
            "{} offers a fix, and a fix addresses an item",
            self.code
        );

        let mut object = Map::new();
        object.insert("code".to_owned(), json!(self.code));
        object.insert("severity".to_owned(), json!("error"));

        if let Some(item) = self.span.item_id() {
            object.insert("item".to_owned(), json!(item));
        }

        object.insert("span".to_owned(), self.span.to_json());

        if let Some(types) = &self.types {
            object.insert("types".to_owned(), types.to_json());
        }

        object.insert(
            "message".to_owned(),
            json!({
                "template": self.template,
                "params": Map::from_iter(
                    self.params
                        .iter()
                        .map(|(name, value)| ((*name).to_owned(), Value::String(value.clone()))),
                ),
            }),
        );

        if !self.fix.is_empty() {
            object.insert(
                "fix".to_owned(),
                Value::Array(self.fix.iter().map(Fix::to_json).collect()),
            );
        }

        object.insert("docs".to_owned(), json!(format!("{DOCS}{}.md", self.code)));
        object.insert(
            "related".to_owned(),
            Value::Array(self.related.iter().map(Span::to_json).collect()),
        );

        Value::Object(object)
    }

    /// The one line a person reads when a client did not ask for JSON.
    pub fn to_line(&self) -> String {
        let place = match &self.span {
            Span::File { file, .. } => file.as_str(),
            Span::Item { item, .. } => item.as_str(),
        };
        format!(
            "{}:{}..{}: {} {}",
            place,
            self.span.from(),
            self.span.to(),
            self.code,
            self.template
        )
    }
}

/// Whether a code's class names an item: `1xxx` names and types, `2xxx` values,
/// `3xxx` declarations, `4xxx` contracts and instructions ([diagnostics.md] §2).
///
/// [contract §6] makes the item and its item-relative span mandatory in those
/// classes, and gives the `0xxx` class — the file, the lexer, and the syntax tree
/// — the file span instead. The `5xxx` class is a request the toolchain refused,
/// so it may name either.
///
/// The class is the digit the catalogued code carries before its three-digit
/// number: `E0132` is number 132 in class 1, `E0508` number 508 in class 5,
/// `E0009` number 9 in class 0.
///
/// [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md
/// [contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
fn names_an_item(code: &str) -> bool {
    let class = code.rsplit_once('-').map_or(code, |(_, rest)| rest);
    matches!(class.chars().nth(2), Some('1'..='4'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::Part;
    use crate::tree::Item;

    const ID: &str = "w1:7k3q9r2mx8tb0c4vdh5n6s1pa";
    const CALLEE: &str = "w1:9f2m1xqke7v0cdtp8rz5n3bau";

    /// The one item of `source`, with the diagnostics it must not have.
    fn parsed(source: &str) -> Item {
        let (tokens, lexical) = crate::lexer::lex("a.warp", source);
        assert!(lexical.is_empty(), "{lexical:?}");
        let (file, diagnostics) = crate::parser::parse("a.warp", source, &tokens);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        file.items.into_iter().next().expect("the source item")
    }

    /// An expected file, parsed: what `corpus` compares a case against.
    fn object(text: &str) -> Value {
        serde_json::from_str(text).expect("an object")
    }

    #[test]
    fn a_file_diagnostic_has_no_item_and_no_fix() {
        let diagnostic = Diagnostic::in_file("WARP-E0011", "missing-final-newline", "a.warp", 4, 4);
        let object = diagnostic.to_json();

        assert_eq!(object["code"], "WARP-E0011");
        assert_eq!(object["severity"], "error");
        assert_eq!(object["span"]["file"], "a.warp");
        assert_eq!(object["span"]["from"], 4);
        assert_eq!(object["message"]["template"], "missing-final-newline");
        assert!(object.get("item").is_none(), "{object}");
        assert!(object.get("fix").is_none(), "{object}");
        assert!(object.get("types").is_none(), "{object}");
        assert_eq!(object["related"], json!([]));
        assert_eq!(
            object["docs"],
            "https://github.com/warp-lang/warp/blob/main/docs/diagnostics/WARP-E0011.md"
        );
    }

    #[test]
    fn an_item_diagnostic_names_the_item_in_both_places() {
        let diagnostic = Diagnostic::in_item("WARP-E0102", "unresolved-name", ID, 118, 131)
            .params(vec![("path", "header::Header".to_owned())]);
        let object = diagnostic.to_json();

        assert_eq!(object["item"], ID);
        assert_eq!(object["span"]["item"], ID);
        assert_eq!(object["span"]["from"], 118);
        assert_eq!(object["span"]["to"], 131);
        assert!(object["span"].get("file").is_none(), "{object}");
        assert_eq!(object["message"]["params"]["path"], "header::Header");
    }

    #[test]
    fn the_item_classes_are_the_ones_that_must_name_an_item() {
        for code in [
            "WARP-E0101",
            "WARP-E0132",
            "WARP-E0201",
            "WARP-E0303",
            "WARP-E0412",
        ] {
            assert!(names_an_item(code), "{code}");
        }
        for code in [
            "WARP-E0009",
            "WARP-E0011",
            "WARP-W0001",
            "WARP-E0504",
            "WARP-E0508",
        ] {
            assert!(!names_an_item(code), "{code}");
        }
    }

    #[test]
    fn the_one_line_form_names_what_the_span_names() {
        assert_eq!(
            Diagnostic::in_file("WARP-E0002", "unexpected-semicolon", "a.warp", 43, 44).to_line(),
            "a.warp:43..44: WARP-E0002 unexpected-semicolon"
        );
        assert_eq!(
            Diagnostic::in_item("WARP-E0102", "unresolved-name", ID, 118, 131).to_line(),
            format!("{ID}:118..131: WARP-E0102 unresolved-name")
        );
    }

    /// The one item of `source`, as the parser builds it.
    const FUNCTION: &str = "module a\n\nfn main() -> Unit {\n    let x = 1\n}\n";

    /// The object of `tests/0002-unexpected-semicolon`, as its `expected.json`
    /// writes it.
    const EXPECTED_IN_A_FILE: &str = r#"{
  "code": "WARP-E0002",
  "severity": "error",
  "span": { "file": "unexpected_semicolon.warp", "from": 62, "to": 63 },
  "message": { "template": "unexpected-semicolon", "params": {} },
  "docs": "https://github.com/warp-lang/warp/blob/main/docs/diagnostics/WARP-E0002.md",
  "related": []
}"#;

    #[test]
    fn a_file_diagnostic_round_trips_through_an_expected_file() {
        let diagnostic = Diagnostic::in_file(
            "WARP-E0002",
            "unexpected-semicolon",
            "unexpected_semicolon.warp",
            62,
            63,
        );

        assert_eq!(diagnostic.to_json(), object(EXPECTED_IN_A_FILE));
    }

    #[test]
    fn an_item_diagnostic_round_trips_through_an_expected_file() {
        let item = parsed(FUNCTION);
        let canonical = crate::canonical::item(&item);
        let body =
            serde_json::from_str::<Value>(&canonical).expect("an item object")["body"].clone();
        let fix = Fix::new("Cast the literal")
            .replace(ID, &item, Part::Body, body.clone())
            .expect("the item's own body decodes");

        let diagnostic = Diagnostic::in_item("WARP-E0101", "type-mismatch", ID, 118, 131)
            .types("U32", "Int")
            .with_fix(fix)
            .with_related(Span::item(CALLEE, 0, 12));

        let expected = json!({
            "code": "WARP-E0101",
            "severity": "error",
            "item": ID,
            "span": { "item": ID, "from": 118, "to": 131 },
            "types": { "expected": "U32", "found": "Int" },
            "message": { "template": "type-mismatch", "params": {} },
            "fix": [ {
                "title": "Cast the literal",
                "edits": [ { "item": ID, "replace": "body", "with": body } ],
            } ],
            "docs": "https://github.com/warp-lang/warp/blob/main/docs/diagnostics/WARP-E0101.md",
            "related": [ { "item": CALLEE, "from": 0, "to": 12 } ],
        });

        assert_eq!(diagnostic.to_json(), expected);
    }
}
