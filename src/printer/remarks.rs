//! §8 rule 6: the remark at the end of the line it belongs to — the first line
//! of an item or an arm, the last line of a field or a statement.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

/// The remark at the end of a text's first line (§8 rule 6).
pub(super) fn remark_on_first_line(text: &str, remark: &Option<String>) -> String {
    let Some(remark) = remark else {
        return text.to_owned();
    };
    match text.find('\n') {
        Some(at) => format!("{} // {}{}", &text[..at], remark, &text[at..]),
        None => format!("{text} // {remark}"),
    }
}

/// The remark at the end of a text's last line.
pub(super) fn remark_on_last_line(text: &str, remark: &Option<String>) -> String {
    let Some(remark) = remark else {
        return text.to_owned();
    };
    match text.rfind('\n') {
        Some(at) => format!("{} // {}{}", &text[..at], remark, &text[at..]),
        None => format!("{text} // {remark}"),
    }
}
