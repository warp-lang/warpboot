//! The printer's tests: the rules a printed form must hold to, and the
//! offsets it reports for each node.

use super::patterns::pattern_text;
use super::*;
use crate::lexer;
use crate::parser;
use crate::tree::{Block, Effect, Expr, File, Fn, Item, Lit, Param, Pattern, Prim, Ty};

fn printed(source: &str) -> String {
    let (tokens, lexical) = lexer::lex("a.warp", source);
    assert!(lexical.is_empty(), "{lexical:?}");
    let (tree, diagnostics) = parser::parse("a.warp", source, &tokens);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    print(&tree)
}

/// Parses `source`, prints it, and reads the printed text back.
fn round_trip(source: &str) -> (String, String) {
    let text = printed(source);
    let (tokens, _) = lexer::lex("a.warp", &text);
    let (tree, diagnostics) = parser::parse("a.warp", &text, &tokens);
    assert!(
        diagnostics.is_empty(),
        "printed text has diagnostics: {diagnostics:?}\n{text}"
    );
    (text.clone(), print(&tree))
}

#[test]
fn an_item_is_a_block_of_text_with_one_blank_line_between_items() {
    let text = printed("module a\n\nfn f() -> Unit {\n    ()\n}\n\nfn g() -> Unit {\n    ()\n}\n");

    assert_eq!(
        text,
        "module a\n\nfn f() -> Unit {\n    ()\n}\n\nfn g() -> Unit {\n    ()\n}\n"
    );
}

#[test]
fn a_wrapped_line_is_never_printed() {
    let text = printed(
        "module a\n\nfn f(a: Int, b: Int, c: Int, d: Int, e: Int, g: Int) -> Int {\n    a + b + c + d + e + g\n}\n",
    );

    assert!(text.contains("\n    a + b + c + d + e + g\n"), "{text}");
}

#[test]
fn operators_have_one_space_and_unary_operators_none() {
    let text = printed(
        "module a

fn f(x: Int) -> Int {
    -x+!x
}
",
    );

    assert!(
        text.contains(
            "    -x + !x
"
        ),
        "{text}"
    );
}

#[test]
fn numbers_print_in_decimal_whatever_base_they_were_written_in() {
    let text = printed(
        "module a\n\nconst a: U32 = 0x5741\nconst b: U32 = 0o17\nconst c: U32 = 0b1010\nconst d: U32 = 1_000\n",
    );

    assert!(text.contains("const a: U32 = 22337"), "{text}");
    assert!(text.contains("const b: U32 = 15"), "{text}");
    assert!(text.contains("const c: U32 = 10"), "{text}");
    assert!(text.contains("const d: U32 = 1000"), "{text}");
}

#[test]
fn a_float_reads_back_as_the_same_value() {
    let (text, again) = round_trip("module a\n\nconst x: F64 = 1.5e3\n");

    assert!(text.contains("const x: F64 = 1500.0"), "{text}");
    assert_eq!(text, again);
}

#[test]
fn else_follows_the_closing_brace_of_its_if() {
    let text = printed(
        "module a\n\nfn f(x: Int) -> Int {\n    if x > 0 {\n        1\n    } else if x < 0 {\n        2\n    } else {\n        3\n    }\n}\n",
    );

    assert!(text.contains("    } else if x < 0 {\n"), "{text}");
    assert!(text.contains("    } else {\n"), "{text}");
    assert!(!text.contains("}\n    else"), "{text}");
}

#[test]
fn a_string_prints_with_the_smallest_escape_set() {
    let text = printed("module a\n\nfn f() -> String {\n    \"a\\tb\\u{1}{{literal}}\"\n}\n");

    assert!(text.contains("\"a\\tb\\u{1}{{literal}}\""), "{text}");
}

#[test]
fn an_interpolation_prints_its_expression() {
    let text = printed("module a\n\nfn f(name: &String) -> String {\n    \"hi {name}\"\n}\n");

    assert!(text.contains("\"hi {name}\""), "{text}");
}

#[test]
fn try_and_a_cast_each_take_one_space() {
    let text = printed("module a\n\nfn f(x: Int) -> Int {\n    try g(x) as Int\n}\n");

    assert!(text.contains("    try g(x) as Int\n"), "{text}");
}

#[test]
fn doc_text_prints_above_the_item() {
    let text = printed("module a\n\n// One.\n// Two.\nfn f() -> Unit {\n    ()\n}\n");

    assert!(
        text.contains("// One.\n// Two.\nfn f() -> Unit {"),
        "{text}"
    );
}

#[test]
fn a_tree_a_client_constructed_prints_too() {
    let tree = File {
        module: vec!["a".to_owned()],
        items: vec![Item::Fn(Fn {
            public: true,
            name: "f".to_owned(),
            type_params: Vec::new(),
            params: vec![Param {
                name: "x".to_owned(),
                ty: Ty::Prim(Prim::Int),
            }],
            returns: Ty::Union(vec![
                Ty::Prim(Prim::Int),
                Ty::Named {
                    path: vec!["Bad".to_owned()],
                    args: Vec::new(),
                },
            ]),
            effects: vec![Effect::Io],
            requires: None,
            ensures: None,
            body: Block {
                statements: Vec::new(),
                value: Some(Box::new(Expr::Name("x".to_owned()))),
                value_remark: None,
                remark: None,
            },
            examples: Vec::new(),
            doc: vec!["A tree from a patch.".to_owned()],
            remark: None,
        })],
    };

    assert_eq!(
        print(&tree),
        "module a\n\n// A tree from a patch.\npub fn f(x: Int) -> Int | Bad effect {io} {\n    x\n}\n"
    );
}

#[test]
fn precedence_is_restored_by_parentheses_where_it_matters() {
    let text =
        printed("module a\n\nfn f(a: Bool, b: Bool, c: Bool) -> Bool {\n    (a || b) && c\n}\n");

    assert!(text.contains("    (a || b) && c\n"), "{text}");
}

#[test]
fn a_pattern_literal_and_a_binding_print_as_written() {
    let text = printed(
        "module a\n\nfn f(p: (Int, Int)) -> Int {\n    match p {\n        (0, x) => x\n        (1, _) => 2\n    }\n}\n",
    );

    assert!(text.contains("        (0, x) => x\n"), "{text}");
    assert!(text.contains("        (1, _) => 2\n"), "{text}");
}

#[test]
fn a_remark_prints_at_the_end_of_the_line_it_belongs_to() {
    let text = printed(
        "module a\n\nfn f() -> Int {\n    let x = 1 // the binding\n    x // the value\n}\n",
    );

    assert!(text.contains("    let x = 1 // the binding\n"), "{text}");
    assert!(text.contains("    x // the value\n"), "{text}");
}

#[test]
fn two_programs_that_differ_only_in_where_a_remark_sits_print_differently() {
    let first =
        printed("module a\n\nfn f() -> Int {\n    let x = 1 // note\n    let y = 2\n    x\n}\n");
    let second =
        printed("module a\n\nfn f() -> Int {\n    let x = 1\n    let y = 2 // note\n    x\n}\n");

    assert_ne!(first, second);
}

#[test]
fn printing_is_idempotent_and_the_tree_survives_it() {
    let (text, again) = round_trip(
        "module a::b\n\n// Docs.\ntype Shape {\n    Dot {\n        at: Point\n    }\n}\n\nerror Bad {\n    got: U32\n}\n\nconst n: U32 = 0x10\n\nprimitive fn read(path: &String) -> Bytes | Bad effect {io}\n\nfn f<'a, T>(values: &'a List<T>, out: &mut List<U8>) -> Int effect {io} requires values.len > 0 {\n    let mut total = 0\n    for value in values {\n        total = total + 1\n    }\n    match total {\n        0 => 0\n        _ => 1\n    }\n}\n\nexample \"works\" {\n    std::assert(f(&l, &o) == 0)\n}\n\ninstruction be_careful for [f] {\n    \"Check the length first.\"\n}\n",
    );

    assert_eq!(text, again);
}

#[test]
fn a_pattern_names_a_case_by_the_path_that_declares_it() {
    let source = "module a\n\nfn f() -> Int {\n    match p {\n        std::IoError => 0\n        a::b::Missing => 1\n    }\n}\n";
    let text = printed(source);

    assert!(text.contains("        std::IoError => 0\n"), "{text}");
    assert!(text.contains("        a::b::Missing => 1\n"), "{text}");
    assert_eq!(text, printed(&text), "a path prints as written, once");
}

#[test]
fn a_literal_pattern_prints_the_value_it_matches() {
    let pattern = Pattern::Lit(Lit::Int(7));
    assert_eq!(pattern_text(&pattern).text(), "7");
    assert_eq!(pattern_text(&Pattern::Lit(Lit::Bool(true))).text(), "true");
    assert_eq!(pattern_text(&Pattern::Wild).text(), "_");
}

/// The item's printed text and its ranges, from a source that parses.
fn item_printed(source: &str) -> Printed {
    let (tokens, lexical) = lexer::lex("a.warp", source);
    assert!(lexical.is_empty(), "{lexical:?}");
    let (tree, diagnostics) = parser::parse("a.warp", source, &tokens);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    item_with_spans(&tree.items[0])
}

/// The text the node at `path` sits on, which must be a node.
fn slice<'a>(printed: &'a Printed, path: &[Step]) -> &'a str {
    let range = printed
        .span(path)
        .unwrap_or_else(|| panic!("no node at {path:?} in {:?}", printed.text()));
    &printed.text()[range]
}

/// `path` under `prefix`.
fn under(prefix: &[Step], path: &[Step]) -> Vec<Step> {
    let mut full = prefix.to_vec();
    full.extend_from_slice(path);
    full
}

#[test]
fn a_node_reports_the_bytes_it_occupies() {
    let printed = item_printed(
        "module a\n\nfn f(point: Point) -> Int {\n    let n = g(point.x, 1)\n    n\n}\n",
    );

    assert_eq!(
        printed.text(),
        "fn f(point: Point) -> Int {\n    let n = g(point.x, 1)\n    n\n}\n"
    );
    assert_eq!(slice(&printed, &[]), printed.text());
    assert_eq!(slice(&printed, &[Step::field("returns")]), "Int");
    assert_eq!(
        slice(
            &printed,
            &[Step::field("params"), Step::index(0), Step::field("ty")]
        ),
        "Point"
    );
    let binding = [
        Step::field("body"),
        Step::field("statements"),
        Step::index(0),
    ];
    assert_eq!(slice(&printed, &binding), "let n = g(point.x, 1)");
    let call = under(&binding, &[Step::field("value")]);
    assert_eq!(slice(&printed, &call), "g(point.x, 1)");
    assert_eq!(
        slice(&printed, &under(&call, &[Step::field("callee")])),
        "g"
    );
    assert_eq!(
        slice(
            &printed,
            &under(&call, &[Step::field("args"), Step::index(0)])
        ),
        "point.x"
    );
    assert_eq!(
        slice(
            &printed,
            &under(&call, &[Step::field("args"), Step::index(1)])
        ),
        "1"
    );
    assert_eq!(
        slice(&printed, &[Step::field("body"), Step::field("value")]),
        "n"
    );
}

#[test]
fn a_field_pattern_and_a_case_report_where_each_part_of_them_sits() {
    let printed = item_printed(
        "module a\n\nfn f(pair: Pair) -> Int {\n    match pair {\n        Point { x: 0, y } => x\n        _ => 0\n    }\n}\n",
    );
    let arm = [
        Step::field("body"),
        Step::field("value"),
        Step::field("arms"),
        Step::index(0),
    ];
    let pattern = under(&arm, &[Step::field("pattern")]);
    assert_eq!(slice(&printed, &pattern), "Point { x: 0, y }");
    assert_eq!(
        slice(
            &printed,
            &under(&pattern, &[Step::field("fields"), Step::index(0)])
        ),
        "x: 0"
    );
    assert_eq!(
        slice(
            &printed,
            &under(
                &pattern,
                &[
                    Step::field("fields"),
                    Step::index(0),
                    Step::field("pattern"),
                ]
            )
        ),
        "0"
    );
    assert_eq!(
        slice(
            &printed,
            &under(&pattern, &[Step::field("fields"), Step::index(1)])
        ),
        "y"
    );
}

#[test]
fn the_file_map_names_an_item_where_the_file_puts_it() {
    let source = "module a\n\nfn f() -> Int {\n    1 + 2\n}\n";
    let (tokens, lexical) = lexer::lex("a.warp", source);
    assert!(lexical.is_empty(), "{lexical:?}");
    let (tree, diagnostics) = parser::parse("a.warp", source, &tokens);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");

    let file = print_with_spans(&tree);
    let item = item_with_spans(&tree.items[0]);
    assert_eq!(file.text(), print(&tree));

    let mut text = String::new();
    item_text(&mut text, &tree.items[0]);
    assert_eq!(text, item.text());

    let at = file
        .span([Step::field("items"), Step::index(0)])
        .expect("the item is at items[0]");
    assert_eq!(&file.text()[at.clone()], item.text());

    let left = [
        Step::field("body"),
        Step::field("value"),
        Step::field("left"),
    ];
    let in_item = item.span(left).expect("the left operand");
    assert_eq!(&item.text()[in_item.clone()], "1");
    let in_file = file
        .span(under(&[Step::field("items"), Step::index(0)], &left))
        .expect("the left operand in the file");
    assert_eq!(in_file.start, at.start + in_item.start);
    assert_eq!(in_file.end, at.start + in_item.end);
}

#[test]
fn every_range_is_inside_the_text_and_on_a_character_boundary() {
    let source = "module a\n\n// Docs.\ntype Shape {\n    Dot {\n        at: Point\n    }\n}\n\nconst greeting: String = \"hi {name}\\t\"\n\nfn f<'a, T>(values: &'a List<T>, out: &mut List<U8>) -> Int effect {io} requires values.len > 0 {\n    let mut total = 0\n    for value in values {\n        total = total + 1\n    }\n    match total {\n        0 => 0\n        _ => 1\n    }\n}\n\nexample \"works\" {\n    std::assert(f(&l, &o) == 0)\n}\n";
    let (tokens, lexical) = lexer::lex("a.warp", source);
    assert!(lexical.is_empty(), "{lexical:?}");
    let (tree, diagnostics) = parser::parse("a.warp", source, &tokens);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");

    let printed = print_with_spans(&tree);
    let mut seen = 0;
    for (path, range) in printed.spans() {
        assert!(range.start <= range.end, "{path:?}");
        assert!(range.end <= printed.text().len(), "{path:?}");
        assert!(printed.text().is_char_boundary(range.start), "{path:?}");
        assert!(printed.text().is_char_boundary(range.end), "{path:?}");
        assert!(!printed.text()[range.clone()].is_empty(), "{path:?}");
        seen += 1;
    }
    assert!(seen > 40, "only {seen} nodes recorded");
}
