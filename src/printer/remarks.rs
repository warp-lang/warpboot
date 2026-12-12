//! §8 rule 6: the remark at the end of the line it belongs to — the first line
//! of an item or an arm, the last line of a field or a statement.
//!
//! [grammar.md]: https://github.com/warp-lang/warp/blob/main/docs/grammar.md

use super::Printed;

/// The remark at the end of a text's first line (§8 rule 6).
pub(super) fn remark_on_first_line(mut text: Printed, remark: &Option<String>) -> Printed {
    let Some(remark) = remark else {
        return text;
    };
    let at = text.text().find('\n').unwrap_or(text.text().len());
    text.insert(at, &format!(" // {remark}"));
    text
}

/// The remark at the end of a text's last line.
pub(super) fn remark_on_last_line(mut text: Printed, remark: &Option<String>) -> Printed {
    let Some(remark) = remark else {
        return text;
    };
    let at = text.text().rfind('\n').unwrap_or(text.text().len());
    text.insert(at, &format!(" // {remark}"));
    text
}
