//! Structural formatting (fork only): `where_aligned_block`.
//!
//! rustfmt writes a `where` clause as a block (`where` alone on a line, one bound per line). This
//! pass, on the formatted text of a file, turns it into one of two forms (STYLE.md §7):
//!
//! ```text
//! impl<Event> Pharos<Event> where Event: 'static + Clone + Send
//! {
//!
//! impl<A, M> Address<M> for Addr<A>
//!
//!     where A: Handler<M> + 'static ,
//!           M: Message              ,
//!
//! {
//! ```
//!
//! A single bound that fits goes on the header line. Otherwise: a blank line after the header, the
//! bounds one per line with `,` aligned (the `:` too, over the names less than
//! `align_cost::WHERE_BOUNDS` wider than the shortest; longer names keep `name: bound`), and a
//! blank line before `{`. Clauses with comments, bounds over several lines or no `{` after them are
//! left as they are.

use crate::config::Config;

/// Rewrites the `where` clauses in `lines`. Returns the new lines and, for each, whether it was
/// written here (the alignment passes leave those alone).
pub(crate) fn layout_where(lines: Vec<String>, config: &Config) -> (Vec<String>, Vec<bool>) {
    let mut out = Vec::with_capacity(lines.len());
    let mut written = Vec::with_capacity(lines.len());
    let unit = if config.hard_tabs() {
        "\t".to_owned()
    } else {
        " ".repeat(config.tab_spaces())
    };
    let mut i = 0;
    while i < lines.len() {
        // `where` at the end of the header, as stock writes it when the bounds are short: the
        // header and a `where` line of its own, for `rewrite`.
        let trailing = lines[i]
            .trim_end()
            .strip_suffix(" where")
            .filter(|h| !h.trim().is_empty() && !lines[i].contains("//"));
        if config.where_aligned_block() && trailing.is_some() && i + 1 < lines.len() {
            let header = trailing.unwrap_or_default().to_owned();
            let split = [header, format!("{}where", indent_of(&lines[i]))];
            let view: Vec<String> = split.iter().chain(&lines[i + 1..]).cloned().collect();
            if let Some((new, used)) = rewrite(&view, 1, &unit, config) {
                for line in new {
                    out.push(line);
                    written.push(true);
                }
                i += used;
                continue;
            }
        }
        if config.where_aligned_block() && lines[i].trim() == "where" && i > 0 {
            if let Some((new, used)) = rewrite(&lines, i, &unit, config) {
                // The header line is already in `out`: replace it.
                out.pop();
                written.pop();
                for line in new {
                    out.push(line);
                    written.push(true);
                }
                i += used;
                continue;
            }
        }
        out.push(lines[i].clone());
        written.push(false);
        i += 1;
    }
    (out, written)
}

fn indent_of(s: &str) -> &str {
    &s[..s.len() - s.trim_start_matches(['\t', ' ']).len()]
}

fn width(s: &str, config: &Config) -> usize {
    crate::align::display_width(s, config.tab_spaces())
}

/// The new lines for the header at `at - 1` and the clause at `at`, and how many lines of the
/// input they replace from `at`.
fn rewrite(
    lines: &[String],
    at: usize,
    unit: &str,
    config: &Config,
) -> Option<(Vec<String>, usize)> {
    let header = &lines[at - 1];
    if header.trim().is_empty() || header.contains("//") {
        return None;
    }
    let indent = indent_of(&lines[at]).to_owned();
    let inner = format!("{indent}{unit}");
    let mut bounds = Vec::new();
    let mut j = at + 1;
    // An empty body or a `;` after the last bound, on its line: `T: Clone, {}`, `T: Clone;`.
    let mut inline_end = None;
    loop {
        let line = lines.get(j)?;
        let code = line.trim();
        if indent_of(line) == indent && (code == "{" || code == "{}") {
            break;
        }
        if indent_of(line) != inner || code.contains("//") {
            return None;
        }
        let (bound, end) = if let Some(b) = code.strip_suffix(", {}") {
            (b, Some("{}"))
        } else if let Some(b) = code.strip_suffix(';') {
            (b.trim_end_matches(','), Some(";"))
        } else if let Some(b) = code.strip_suffix(',') {
            (b, None)
        } else if lines
            .get(j + 1)
            .is_some_and(|l| indent_of(l) == indent && matches!(l.trim(), "{" | "{}"))
        {
            // The last bound without its comma, as stock writes a single one.
            (code, None)
        } else {
            return None;
        };
        bounds.push(split_bound(bound.trim_end())?);
        if end.is_some() {
            inline_end = end;
            break;
        }
        j += 1;
    }
    if bounds.is_empty() {
        return None;
    }
    let terminator = inline_end.unwrap_or_else(|| lines[j].trim());

    if let [(lhs, rhs)] = bounds.as_slice() {
        let one_line = format!("{} where {lhs}: {rhs}", header.trim_end());
        match inline_end {
            Some(end) => {
                let space = if end == ";" { "" } else { " " };
                let line = format!("{one_line}{space}{end}");
                if width(&line, config) <= config.max_width() {
                    return Some((vec![line], j - at + 1));
                }
            }
            None if width(&one_line, config) <= config.max_width() => {
                return Some((vec![one_line, lines[j].clone()], j - at + 1));
            }
            None => {}
        }
    }
    if terminator == ";" {
        return None;
    }

    // The `:` aligns over the names within `align_cost::WHERE_BOUNDS` of the shortest; longer ones
    // are outliers and keep `name: bound`.
    let widths: Vec<usize> = bounds.iter().map(|(l, _)| l.chars().count()).collect();
    let min = *widths.iter().min().unwrap();
    let close = |w| crate::align_cost::WHERE_BOUNDS.accepts(crate::align_cost::Cost::of([min, w]));
    let target = widths.iter().copied().filter(|&w| close(w)).max().unwrap();
    let items: Vec<String> = bounds
        .iter()
        .map(|(lhs, rhs)| {
            let w = lhs.chars().count();
            let pad = " ".repeat(if close(w) { target - w } else { 0 });
            format!("{lhs}{pad}: {rhs}")
        })
        .collect();
    let item_width = items.iter().map(|i| i.chars().count()).max().unwrap();
    let mut new = vec![header.clone(), String::new()];
    for (k, item) in items.iter().enumerate() {
        let lead = if k == 0 { "where " } else { "      " };
        let pad = " ".repeat(item_width - item.chars().count());
        new.push(format!("{inner}{lead}{item}{pad} ,"));
    }
    new.push(String::new());
    // An empty body is never expanded: `{}`, also when written `{` / `}`.
    let empty_split = terminator == "{"
        && lines
            .get(j + 1)
            .is_some_and(|l| indent_of(l) == indent && l.trim() == "}");
    if terminator == "{}" || empty_split {
        new.push(format!("{indent}{{}}"));
    } else {
        new.push(lines[j].clone());
    }
    Some((new, j - at + 1 + usize::from(empty_split)))
}

/// Splits `T: Bound + Other` at its first `:` that is not part of `::`.
fn split_bound(bound: &str) -> Option<(String, String)> {
    let b = bound.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b':' {
            if b.get(i + 1) == Some(&b':') {
                i += 2;
                continue;
            }
            let lhs = bound[..i].trim_end();
            let rhs = bound[i + 1..].trim_start();
            if lhs.is_empty() || rhs.is_empty() {
                return None;
            }
            return Some((lhs.to_owned(), rhs.to_owned()));
        }
        i += 1;
    }
    None
}
