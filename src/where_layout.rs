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
//! A single short bound that fits goes on the header line: at most 50 characters and 5
//! components. Otherwise: a blank line after the header, the bounds one per line with `,` aligned
//! (the `:` too, over the names less than `align_cost::WHERE_BOUNDS` wider than the shortest;
//! longer names keep `name: bound`; a single bound has no comma), and a blank line before `{`.
//! Clauses with comments, bounds over several lines or no `{` after them are left as they are.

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

/// A bound longer than this, `T: …` included, goes in the block form (decided).
const INLINE_MAX_CHARS: usize = 50;

/// A bound with more components than this goes in the block form (decided). A component is a name,
/// a path (`std::fmt::Debug`) or a lifetime: `T: SpawnHandle<String> + Send` has 4.
const INLINE_MAX_PARTS: usize = 5;

/// Whether a predicate as written in the code is short enough for the header line.
pub(crate) fn short_predicate(text: &str) -> bool {
    let text: Vec<&str> = text.split_whitespace().collect();
    short_text(&text.join(" "))
}

/// Whether a single bound is short enough for the header line: `where Event: 'static + Clone`.
fn short_bound(lhs: &str, rhs: &str) -> bool {
    short_text(&format!("{lhs}: {rhs}"))
}

fn short_text(text: &str) -> bool {
    let path = |c: char| c.is_alphanumeric() || c == '_' || c == '\'' || c == ':';
    let parts = text
        .split(|c: char| !path(c))
        .map(|w| w.trim_matches(':'))
        .filter(|w| !w.is_empty())
        .count();
    text.chars().count() <= INLINE_MAX_CHARS && parts <= INLINE_MAX_PARTS
}

/// Consecutive one-line empty impls with a `where` clause align their `for`, `where` and `{}`
/// (decided): they stay on one line because they are alike, so they line up.
///
/// ```text
/// impl<T> Custom       for T where T: SpawnHandle<String> + SpawnHandle<u8>  + Send + Sync {}
/// impl<T> CustomLonger for T where T: SpawnHandle<String> + SpawnHandle<u16> + Send + Sync {}
/// ```
pub(crate) fn align_where_impls(lines: &mut [String], written: &mut [bool], config: &Config) {
    let parts: Vec<Option<[String; 4]>> = lines.iter().map(|l| impl_parts(l)).collect();
    let mut i = 0;
    while i < lines.len() {
        let mut j = i;
        while j < lines.len() && parts[j].is_some() && indent_of(&lines[j]) == indent_of(&lines[i])
        {
            j += 1;
        }
        if j - i >= 2 {
            let mut run: Vec<[String; 4]> = parts[i..j].iter().flatten().cloned().collect();
            align_terms(&mut run);
            let col = |k: usize| run.iter().map(|p| p[k].chars().count()).max().unwrap_or(0);
            let (a, b, c) = (col(0), col(1), col(2));
            let new: Vec<String> = run
                .iter()
                .map(|p| {
                    let pad = |k: usize, w: usize| " ".repeat(w - p[k].chars().count());
                    format!(
                        "{}{}{} {}{} {}{} {}",
                        indent_of(&lines[i]),
                        p[0],
                        pad(0, a),
                        p[1],
                        pad(1, b),
                        p[2],
                        pad(2, c),
                        p[3]
                    )
                })
                .collect();
            if new
                .iter()
                .all(|l| width(l, config) <= crate::align::MAX_ALIGNED_WIDTH)
            {
                for (k, line) in new.into_iter().enumerate() {
                    lines[i + k] = line;
                    written[i + k] = true;
                }
            }
        }
        i = j.max(i + 1);
    }
}

/// When the `where` clauses of a run have the same number of terms, the terms line up too:
/// `SpawnHandle<u8>  + Send` / `SpawnHandle<u16> + Send`.
fn align_terms(run: &mut [[String; 4]]) {
    let terms: Vec<Vec<String>> = run.iter().map(|p| split_terms(&p[2])).collect();
    let n = terms[0].len();
    if n < 2 || terms.iter().any(|t| t.len() != n) {
        return;
    }
    let widths: Vec<usize> = (0..n)
        .map(|k| {
            terms
                .iter()
                .map(|t| t[k].chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    for (p, t) in run.iter_mut().zip(&terms) {
        let mut clause = String::new();
        for (k, term) in t.iter().enumerate() {
            clause.push_str(term);
            if k + 1 < n {
                clause.push_str(&" ".repeat(widths[k] - term.chars().count()));
                clause.push_str(" + ");
            }
        }
        p[2] = clause;
    }
}

/// `where T: A + B<C + D>` cut at the ` + ` outside of `<>` and `()`: `where T: A`, `B<C + D>`.
fn split_terms(clause: &str) -> Vec<String> {
    let (mut depth, mut start, mut terms) = (0i32, 0, Vec::new());
    for (k, c) in clause.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' if !clause[..k].ends_with('-') => depth -= 1,
            ')' | ']' => depth -= 1,
            '+' if depth == 0 && clause[..k].ends_with(' ') && clause[k + 1..].starts_with(' ') => {
                terms.push(clause[start..k - 1].to_owned());
                start = k + 2;
            }
            _ => {}
        }
    }
    terms.push(clause[start..].to_owned());
    terms
}

/// A one-line empty trait impl with a `where` clause, cut before `for`, `where` and `{}`:
/// `impl<T> X`, `for T`, `where T: Y`, `{}`.
fn impl_parts(line: &str) -> Option<[String; 4]> {
    let code = line.trim();
    if !(code.starts_with("impl") || code.starts_with("unsafe impl")) || code.contains(['"', '/']) {
        return None;
    }
    let body = code.strip_suffix(" {}")?;
    // The positions of ` for ` and ` where ` outside of `<>` and `()`.
    let (mut depth, mut at_for, mut at_where) = (0i32, None, None);
    for (k, c) in body.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' if !body[..k].ends_with('-') => depth -= 1,
            ')' | ']' => depth -= 1,
            ' ' if depth == 0 => {
                let rest = &body[k..];
                if at_for.is_none() && rest.starts_with(" for ") {
                    at_for = Some(k);
                } else if at_for.is_some() && rest.starts_with(" where ") {
                    at_where = Some(k);
                    break;
                }
            }
            _ => {}
        }
    }
    let (f, w) = (at_for?, at_where?);
    Some([
        body[..f].to_owned(),
        body[f + 1..w].to_owned(),
        body[w + 1..].to_owned(),
        "{}".to_owned(),
    ])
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

    let single = match bounds.as_slice() {
        [(lhs, rhs)] if short_bound(lhs, rhs) => Some((lhs, rhs)),
        _ => None,
    };
    if let Some((lhs, rhs)) = single {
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
        // A single bound has no comma (corpus 59 of 59): `where T: Send + Sync`.
        if items.len() == 1 {
            new.push(format!("{inner}{lead}{item}"));
            continue;
        }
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
