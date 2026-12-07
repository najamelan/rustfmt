//! Structural formatting (fork only): `anchor_alignment`.
//!
//! Consecutive lines with the same indentation whose first `=`, `:` or `=>` (the anchor, outside
//! any delimiters) is the same are aligned on it:
//!
//! ```text
//! let c           = inner.get_config();
//! let buffer_size = c.max_write_buffer_size;
//!
//! observers : Vec<Option< Sender<Event> >>,
//! free_slots: Vec<usize>,
//! ```
//!
//! A blank line, a line without an anchor or a line with another indentation ends a group. A new
//! group starts when the widths before the anchor would cost more than `align_cost::ANCHOR` allows;
//! the line at the split goes with the side whose neighbour is closer in width. A group
//! whose lines would pass `MAX_ALIGNED_WIDTH` columns is not aligned.
//!
//! This runs on the formatted text of a file. Formatting writes these lines without padding, so
//! running it again gives the same result. Code that is not formatted (`#[rustfmt::skip]`, macro
//! calls that cannot be formatted) is aligned too: rustfmt only knows those ranges by source line,
//! which does not match the output.

use crate::config::Config;

use crate::align_cost::{self as cost, Cost};

/// An aligned line may be this wide (STYLE.md §8).
pub(crate) const MAX_ALIGNED_WIDTH: usize = 150;

/// Keywords that start lines which are never aligned on their anchor.
const SKIP_KEYWORDS: &[&str] = &[
    "fn",
    "impl",
    "where",
    "if",
    "else",
    "match",
    "while",
    "for",
    "loop",
    "return",
    "struct",
    "enum",
    "trait",
    "use",
    "mod",
    "unsafe",
    "async",
    "extern",
    "macro_rules",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Anchor {
    Eq,
    Colon,
    FatArrow,
}

/// A line that can take part in a group.
struct Candidate {
    /// Byte index of the line in the list of lines.
    line: usize,
    indent: String,
    /// The code before the anchor, without indentation and trailing spaces.
    left: String,
    anchor: Anchor,
    /// The code after the anchor.
    right: String,
    /// A shorthand field, `buffer_size,`: it counts for the width of a `:` group but is left as
    /// it is.
    shorthand: bool,
}

/// The state of the lexer between lines.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Code,
    /// In a string; for a raw string, the number of `#`.
    Str(Option<usize>),
    /// In a block comment, with its nesting depth.
    Comment(usize),
}

pub(crate) fn align_anchors(text: &mut String, config: &Config) {
    if config.one_line_attributes() {
        layout_inline_attrs(text, config);
    }
    // `where` clauses first: the alignment passes leave the lines written there alone.
    let lines = text.split('\n').map(str::to_owned).collect();
    let (owned, written) = crate::where_layout::layout_where(lines, config);
    if !config.anchor_alignment() {
        *text = owned.join("\n");
        return;
    }
    let mut owned = owned;
    let mut written = written;
    // Runs of one-line `mod` and `use` items are laid out here, and left alone afterwards.
    layout_item_runs(&mut owned, &mut written);
    crate::where_layout::align_where_impls(&mut owned, &mut written, config);
    let where_lines = written.clone();
    let written = {
        let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
        skip_use_blocks(&lines, written)
    };
    let scan_all = |lines: &[&str]| {
        let mut state = State::Code;
        let mut candidates: Vec<Option<Candidate>> = Vec::with_capacity(lines.len());
        let mut code = Vec::with_capacity(lines.len());
        for (i, line) in lines.iter().enumerate() {
            let start = state;
            let found = scan(line, &mut state);
            let in_code = start == State::Code && state == State::Code && !written[i];
            code.push(in_code);
            candidates.push(match found {
                Some(at) if in_code => candidate(i, line, at),
                None if in_code => shorthand_field(i, line),
                _ => None,
            });
        }
        (candidates, code)
    };
    // Lines that will be aligned on their anchor space their common generic brackets alike.
    let (candidates, _) = scan_all(&owned.iter().map(String::as_str).collect::<Vec<_>>());
    harmonize_generic_groups(&mut owned, &candidates);
    align_let_tuples(&mut owned, &candidates, config.tab_spaces());
    let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
    let (candidates, code) = scan_all(&lines);

    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let mut anchored = vec![false; lines.len()];
    let mut group: Vec<&Candidate> = Vec::new();
    // The group before the current one, for a lone line after a blank line.
    let mut prev: Vec<&Candidate> = Vec::new();
    // An arm that costs much for its width joins only for a high benefit: a body of the same
    // form, `x if x.is_null() => WireType::IncomingSend ,` /
    // `_                => WireType::IncomingCall ,` (corpus).
    let like = |c: &Candidate, last: &Candidate, group: &[&Candidate]| {
        same_indent(c, last) && c.anchor == last.anchor && anchor_cost_ok(group, c, last)
    };
    for (i, cand) in candidates.iter().enumerate() {
        let head = |c: &Candidate| c.anchor == Anchor::FatArrow && c.right.trim().is_empty();
        // The last alternative of a vertical or-pattern: its `=>` lines up with the `|` above,
        // not with the arms around it.
        let or_tail = |c: &Candidate| {
            c.anchor == Anchor::FatArrow
                && c.line > 0
                && lines[c.line - 1].trim_end().ends_with('|')
                && lines[c.line - 1].starts_with(&c.indent)
                && !lines[c.line - 1][c.indent.len()..].starts_with([' ', '\t'])
        };
        let joins = match (cand, group.last()) {
            (Some(c), Some(last)) => {
                last.line + 1 == i
                    && !head(c)
                    && !head(last)
                    && !or_tail(c)
                    && !or_tail(last)
                    && like(c, last, &group)
            }
            _ => false,
        };
        // A lone line after one blank line joins the group before it when it has the same
        // structure (the pattern of an arm, the value of a `let` or field) and the group's own
        // lines do not change:
        // `( &Method::GET, "/big_file.html" ) =>` / blank /
        // `( &Method::GET, "/no_file.html"  ) =>`.
        let lone = match (cand, prev.last()) {
            (Some(c), Some(last)) if group.is_empty() => {
                let next_joins = candidates
                    .get(i + 1)
                    .and_then(Option::as_ref)
                    .map_or(false, |n| {
                        n.line == i + 1 && n.indent == c.indent && n.anchor == c.anchor && !head(n)
                    });
                // A group of one: an arm whose or-pattern lines are above it.
                let or_pattern = last.line > 0 && {
                    let above = &out[last.line - 1];
                    above.trim_end().ends_with('|')
                        && above.starts_with(&last.indent)
                        && !above[last.indent.len()..].starts_with([' ', '\t'])
                };
                last.line + 2 == i
                    && lines[last.line + 1].trim().is_empty()
                    && !next_joins
                    && !head(last)
                    && (prev.len() >= 2 || last.anchor == Anchor::FatArrow && or_pattern)
                    && like(c, last, &prev)
                    && match last.anchor {
                        Anchor::FatArrow => {
                            crate::align_columns::patterns_alike(&last.left, &c.left)
                        }
                        _ => crate::align_columns::values_alike(&last.right, &c.right),
                    }
            }
            _ => false,
        };
        if lone {
            let c = cand.as_ref().unwrap();
            let mut with = out.clone();
            let mut with_anchored = anchored.clone();
            let mut extended = prev.clone();
            extended.push(c);
            apply(
                &extended,
                &mut with,
                &mut with_anchored,
                config.tab_spaces(),
            );
            if prev.iter().all(|g| out[g.line] == with[g.line]) {
                (out, anchored) = (with, with_anchored);
            }
            prev.clear();
            continue;
        }
        // A run split because the widths differ too much: the line at the split goes with the
        // side whose neighbour is closer in width, so the similar lines align and the outlier
        // stands alone.
        let mut carry = None;
        if let (false, Some(c), [.., before, last]) = (joins, cand, group.as_slice()) {
            let adjacent = last.line + 1 == i && c.indent == last.indent && c.anchor == last.anchor;
            let w = width(&last.left);
            let closer = w.abs_diff(width(&c.left)) < w.abs_diff(width(&before.left));
            if adjacent
                && !head(c)
                && !or_tail(c)
                && !or_tail(last)
                && closer
                && like(c, last, &[*last])
            {
                carry = group.pop();
            }
        }
        if !joins {
            apply(&group, &mut out, &mut anchored, config.tab_spaces());
            if !group.is_empty() {
                prev = std::mem::take(&mut group);
            }
            group.extend(carry);
        }
        if let Some(c) = cand {
            group.push(c);
        }
    }
    apply(&group, &mut out, &mut anchored, config.tab_spaces());
    // Column alignment works on the part after the anchor, so it cannot move the anchors.
    let split: Vec<Option<usize>> = candidates
        .iter()
        .enumerate()
        .map(|(i, c)| c.as_ref().map(|c| out[i].len() - c.right.len()))
        .collect();
    let tab = config.tab_spaces();
    crate::align_columns::align_columns(&mut out, &code, &anchored, &split, tab);
    if config.one_line_like_structs() {
        align_struct_names(&mut out, &code);
    }
    if config.match_arm_commas_aligned() {
        align_arm_commas(&mut out, &code);
    }
    align_call_columns(&mut out, &code, &split);
    align_written_where(&mut out, &code, tab);
    realign_commas(&mut out, &code);
    align_let_semicolons(&mut out, &code, &split);
    align_chain_parens(&mut out, &code);
    align_attr_closers(&mut out, &code);
    // Lines from the `where` layout are code too.
    let mut code: Vec<bool> = code
        .iter()
        .zip(&where_lines)
        .map(|(&c, &w)| c || w)
        .collect();
    if config.struct_lit_brace_next_line() {
        (out, code) = bracket_next_line(out, code);
    }
    if config.structural_blank_lines() {
        (out, code) = blank_before_method_closers(out, code);
    }
    if config.empty_item_single_line() {
        out = join_empty_bodies(out, &code);
    }
    if config.structural_blank_lines() {
        out = space_trait_bounds(out);
    }
    *text = out.join("\n");
}

/// Structural formatting (`struct_lit_brace_next_line`): an array on several lines that is a
/// value, after `=`, `=>` or `return`, or the arguments of a macro, has its `[` on a line of its
/// own, like the `{` of a struct literal (decided):
///
/// ```text
/// let env =
/// [
///    ( "GITOFISH_REPO", target.name.clone() ) ,
/// ];
/// ```
///
/// Not an argument of a call: `call( [` stays. A `&` before the `[` goes with it: `=` / `&[`.
fn bracket_next_line(out: Vec<String>, code: Vec<bool>) -> (Vec<String>, Vec<bool>) {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut res: Vec<String> = Vec::with_capacity(out.len());
    let mut res_code: Vec<bool> = Vec::with_capacity(code.len());
    for (i, line) in out.iter().enumerate() {
        let t = line.trim_end();
        // A reference to the array goes along: `= &[` gives `=` / `&[` (decided).
        let (before, opener) = match t.strip_suffix('[').map(str::trim_end) {
            Some(b) if b.ends_with('&') && !b.ends_with("&&") => {
                (Some(b[..b.len() - 1].trim_end()), "&[")
            }
            b => (b, "["),
        };
        let value = before.is_some_and(|b| {
            let word = b.trim_start();
            (b.ends_with('=') && !b.ends_with("==") && !b.ends_with("!="))
                || b.ends_with("=>")
                || (b.ends_with('!') && !b.ends_with("#!"))
                || word == "return"
                || b.ends_with(" return")
        });
        // The `]` that closes it, at the same indentation.
        let closes = || {
            out[i + 1..]
                .iter()
                .zip(&code[i + 1..])
                .find(|(l, _)| !l.trim().is_empty() && indent(l) <= indent(line))
                .is_some_and(|(l, &c)| {
                    c && indent(l) == indent(line) && l.trim_start().starts_with(']')
                })
        };
        if code[i] && value && !t.trim_start().starts_with("//") && closes() {
            res.push(before.unwrap().to_owned());
            res_code.push(true);
            res.push(format!("{}{opener}", &line[..indent(line)]));
            res_code.push(true);
        } else {
            res.push(line.clone());
            res_code.push(code[i]);
        }
    }
    (res, res_code)
}

/// A blank line between a trait header ending in `:` and its bounds on the deeper lines below,
/// like the one before a `where` clause (decided, `PeerExec`).
fn space_trait_bounds(out: Vec<String>) -> Vec<String> {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut res: Vec<String> = Vec::with_capacity(out.len());
    for (i, line) in out.iter().enumerate() {
        res.push(line.clone());
        let t = line.trim();
        let header = t.ends_with(':')
            && !t.ends_with("::")
            && !t.starts_with("//")
            && (t.starts_with("trait ") || t.contains(" trait "));
        let deeper = out
            .get(i + 1)
            .is_some_and(|n| !n.trim().is_empty() && indent(n) > indent(line));
        if header && deeper {
            res.push(String::new());
        }
    }
    res
}

/// A line that closes a block or an argument list and calls a method on it: `}).await`.
pub(crate) fn method_closer(line: &str) -> bool {
    let rest = line.trim_start();
    rest.starts_with(['}', ')']) && rest.trim_start_matches(['}', ')', ']']).starts_with('.')
}

/// A line that ends with an opening delimiter.
pub(crate) fn opens_delimiter(line: &str) -> bool {
    line.trim_end().ends_with(['{', '(', '['])
}

/// Exactly one blank line above a line that closes a block or an argument list and calls a method
/// on it: `}.boxed() }`, `}).await`, `).expect( "…" )`. Not after an opening delimiter: that is
/// empty.
fn blank_before_method_closers(out: Vec<String>, code: Vec<bool>) -> (Vec<String>, Vec<bool>) {
    let mut res: Vec<String> = Vec::with_capacity(out.len());
    let mut res_code: Vec<bool> = Vec::with_capacity(code.len());
    for (line, c) in out.into_iter().zip(code) {
        if c && method_closer(&line) {
            while res.len() > 1 && res.last().is_some_and(|l| l.trim().is_empty()) {
                res.pop();
                res_code.pop();
            }
            let after_open = res.last().is_some_and(|l| opens_delimiter(l));
            if !res.is_empty() && !after_open {
                res.push(String::new());
                res_code.push(false);
            }
        }
        res.push(line);
        res_code.push(c);
    }
    (res, res_code)
}

/// An empty body is never expanded: a header followed by `{` / `}` or by `{}` on the next line,
/// at the same indentation, becomes `header {}`: `fn g<F>( f: F ) where F: Fn()` / `{` / `}`.
fn join_empty_bodies(out: Vec<String>, code: &[bool]) -> Vec<String> {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut res: Vec<String> = Vec::with_capacity(out.len());
    let mut i = 0;
    while i < out.len() {
        let line = &out[i];
        let head = line.trim_end();
        let is_header = code[i]
            && !head.trim().is_empty()
            && !head.trim_start().starts_with("//")
            && !head.ends_with([',', ';', '{', '(', '[', '=', '|', '}'])
            && !head.ends_with("=>");
        let same = |k: usize| code.get(k) == Some(&true) && indent(&out[k]) == indent(line);
        // The last line of a header continued on deeper lines: a trait's bounds.
        let opens_at = |k: usize, at: usize| {
            code.get(k) == Some(&true) && indent(&out[k]) == at && out[k].trim() == "{"
        };
        let closes_at = |k: usize, at: usize| {
            code.get(k) == Some(&true) && indent(&out[k]) == at && out[k].trim().starts_with('}')
        };
        if is_header && i + 2 < out.len() {
            let at = indent(&out[i + 1]);
            if at < indent(line) && opens_at(i + 1, at) && closes_at(i + 2, at) {
                res.push(format!("{head} {{{}", out[i + 2].trim()));
                i += 3;
                continue;
            }
        }
        if is_header && same(i + 1) {
            let next = out[i + 1].trim();
            // `{}` with what follows it: `{};`, `{},`.
            let joined = if next.starts_with("{}") {
                Some((format!("{head} {next}"), 2))
            } else if next == "{" && same(i + 2) && out[i + 2].trim().starts_with('}') {
                Some((format!("{head} {{{}", out[i + 2].trim()), 3))
            } else {
                None
            };
            if let Some((l, n)) = joined {
                res.push(l);
                i += n;
                continue;
            }
        }
        res.push(line.clone());
        i += 1;
    }
    res
}

/// Whether `line` is a match arm on one line: a ` => ` outside delimiters and strings, with a
/// body after it that does not end in a block.
fn one_line_arm(line: &str) -> bool {
    let t = line.trim();
    if t.starts_with("//") || t.starts_with('.') || t.starts_with('|') {
        return false;
    }
    let b = t.as_bytes();
    let (mut depth, mut i, mut arrow) = (0i32, 0, None);
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'=' if depth == 0 && b.get(i + 1) == Some(&b'>') && arrow.is_none() => arrow = Some(i),
            _ => {}
        }
        i += 1;
    }
    let Some(at) = arrow else { return false };
    let body = t[at + 2..].trim().trim_end_matches(',').trim_end();
    // A block body, `=> {}` or `=> unsafe { … }`, has no comma to align. A body that only ends
    // with a block, `=> ROOT | if exec { 1 } else { 0 },`, does.
    let block = body.starts_with('{')
        || ["unsafe", "async", "loop", "while", "for", "match"]
            .iter()
            .any(|k| {
                body.strip_prefix(k)
                    .is_some_and(|r| r.starts_with([' ', '{']))
            });
    depth == 0 && !body.is_empty() && !body.ends_with('{') && !(block && body.ends_with('}'))
}

/// Consecutive one-line crate attributes have their closing `]` aligned, in parts that need at
/// most `cost::ATTR_CLOSERS` spaces. Not item attributes: `#[ test ]` above a long `#[ cfg_attr( …
/// ) ]` would be padded far for nothing.
///
/// ```text
/// #![ doc = include_str!("../README.md")                      ]
/// #![ doc   ( html_root_url = "https://docs.rs/thespis_impl" ) ]
/// ```
fn align_attr_closers(out: &mut [String], code: &[bool]) {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let attrs: Vec<bool> = out
        .iter()
        .zip(code)
        .map(|(l, &c)| {
            let t = l.trim();
            c && t.starts_with("#![") && t.ends_with(']')
        })
        .collect();
    let attr = |k: usize| attrs[k];
    let mut i = 0;
    while i < out.len() {
        if !attr(i) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < out.len() && attr(j) && indent(&out[j]) == indent(&out[i]) {
            j += 1;
        }
        // The attribute without its closing `]` and the spaces before it. The `)` of an argument
        // list goes with the `]`: `) ]` ends the line as one terminator.
        let heads: Vec<(String, bool)> = (i..j)
            .map(|k| {
                let t = out[k].trim_end();
                let head = t[..t.len() - 1].trim_end();
                // `#![ name( … ) ]`: the `)` closes the attribute's own arguments.
                let name_end = head
                    .find('[')
                    .map(|b| b + 1)
                    .and_then(|b| {
                        let rest = head[b..].trim_start();
                        let start = head.len() - rest.len();
                        rest.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'))
                            .map(|n| start + n)
                    })
                    .unwrap_or(0);
                let own_args = head[name_end..].trim_start().starts_with('(')
                    && head[name_end..]
                        .find('(')
                        .and_then(|o| crate::align_columns::matching_close(head, name_end + o))
                        == Some(head.len() - 1);
                match head.strip_suffix(')') {
                    Some(h) if own_args && h.ends_with(' ') => (h.trim_end().to_owned(), true),
                    _ => (head.to_owned(), false),
                }
            })
            .collect();
        // The `(` after the names lines up too, however many arguments follow: the arguments
        // are one unit here. `#![ name` and the arguments after `( `, for those lines.
        let split: Vec<Option<(String, String)>> = heads
            .iter()
            .map(|(h, paren)| {
                let open = h.find('(').filter(|_| *paren)?;
                let name = h[..open].trim_end().to_owned();
                let args = h[open + 1..].trim_start();
                (h[open + 1..].starts_with(' ') && !args.is_empty())
                    .then(|| (name, args.to_owned()))
            })
            .collect();
        let names = split.iter().flatten().map(|(n, _)| n.chars().count());
        let (lo, hi) = names.fold((usize::MAX, 0), |(lo, hi), w| (lo.min(w), hi.max(w)));
        let heads: Vec<(String, bool)> = if hi > 0 && cost::ATTR_NAMES.accepts(Cost::of([lo, hi])) {
            heads
                .into_iter()
                .zip(&split)
                .map(|(head, s)| match s {
                    Some((name, args)) => {
                        let pad = " ".repeat(hi - name.chars().count());
                        (format!("{name}{pad}( {args}"), true)
                    }
                    None => head,
                })
                .collect()
        } else {
            heads
        };
        // 2 = ` )`
        let widths: Vec<usize> = heads
            .iter()
            .map(|(h, paren)| h.chars().count() + if *paren { 2 } else { 0 })
            .collect();
        for (start, end) in spread_parts(&widths, cost::ATTR_CLOSERS) {
            let max = widths[start..end].iter().copied().max().unwrap_or(0);
            for k in start..end {
                let pad = " ".repeat(max - widths[k] + 1);
                out[i + k] = match &heads[k] {
                    (h, true) => format!("{h}{pad}) ]"),
                    (h, false) => format!("{h}{pad}]"),
                };
            }
        }
        i = j;
    }
}

/// Structural formatting (`match_arm_commas_aligned`): consecutive one-line match arms have their
/// commas aligned, ` ,`, in parts that need at most `cost::ARM_COMMAS` spaces. The last arm of a
/// match has a comma only when it is aligned with others.
fn align_arm_commas(out: &mut [String], code: &[bool]) {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut i = 0;
    while i < out.len() {
        // A trailing comment is not part of the arm: it neither moves the commas nor gets one.
        let arm = |l: &str| split_line_comment(l).0.trim_end().to_owned();
        if !code[i] || !one_line_arm(&arm(&out[i])) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < out.len()
            && code[j]
            && one_line_arm(&arm(&out[j]))
            && indent(&out[j]) == indent(&out[i])
            && arm(&out[j - 1]).ends_with(',')
        {
            j += 1;
        }
        // The last arm of the match: the next line closes it.
        let closes: Vec<bool> = (i..j)
            .map(|k| {
                out.get(k + 1).map_or(false, |n| {
                    n.trim_start().starts_with('}') && indent(n) < indent(&out[k])
                })
            })
            .collect();
        let body = |l: &str| arm(l).trim_end_matches(',').trim_end().to_owned();
        let widths: Vec<usize> = (i..j).map(|k| width(&body(&out[k]))).collect();
        for (start, end) in spread_parts(&widths, cost::ARM_COMMAS) {
            let col = widths[start..end].iter().max().copied().unwrap_or(0);
            let fits = col + 2 <= MAX_ALIGNED_WIDTH;
            for k in i + start..i + end {
                let b = body(&out[k]);
                let had_comma = arm(&out[k]).ends_with(',');
                let comment = match split_line_comment(&out[k]).1 {
                    "" => String::new(),
                    c => format!(" {c}"),
                };
                out[k] = if end - start > 1 && fits {
                    format!("{b}{} ,{comment}", " ".repeat(col - width(&b)))
                } else if closes[k - i] || !had_comma {
                    format!("{b}{comment}")
                } else {
                    format!("{b},{comment}")
                };
            }
        }
        i = j;
    }
}

/// A line split before its trailing `//` comment, outside string and character literals: the code
/// and the comment, which is empty when there is none.
fn split_line_comment(line: &str) -> (&str, &str) {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            // A character literal, `'"'` or `'\''`, not a lifetime.
            b'\'' if b.get(i + 2) == Some(&b'\'') => i += 2,
            b'\'' if b.get(i + 1) == Some(&b'\\') => {
                i += 3;
                while i < b.len() && b[i] != b'\'' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'/') => return (&line[..i], line[i..].trim_end()),
            _ => {}
        }
        i += 1;
    }
    (line, "")
}

/// In a one-line struct, the byte offset of the end of its name and of what follows the name, if
/// that is `(` or `{`: `#[ derive( Debug ) ] pub struct Join { pub nick: String }`.
fn struct_name_end(line: &str) -> Option<(usize, usize)> {
    let t = line.trim_end();
    if !(t.ends_with('}') || t.ends_with(';')) {
        return None;
    }
    let start = t.find("struct ")? + "struct ".len();
    let before = t[..start - "struct ".len()].trim_end();
    let plain = before.chars().all(char::is_whitespace)
        || before.ends_with("pub")
        || before.ends_with("pub(crate)")
        || before.ends_with(']');
    if !plain {
        return None;
    }
    let end = start
        + t[start..]
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(t.len() - start);
    let rest = end + (t[end..].len() - t[end..].trim_start().len());
    matches!(t[rest..].chars().next(), Some('(' | '{')).then_some((end, rest))
}

/// Consecutive one-line structs whose names start in the same column: the names are padded so that
/// the fields start in the same column too, `NewChatMsg( pub String );` / `Join      { … }`.
fn align_struct_names(out: &mut [String], code: &[bool]) {
    let mut i = 0;
    while i < out.len() {
        let name_col = |l: &str| {
            struct_name_end(l).map(|(end, _)| {
                let start = l[..end].rfind(|c: char| !(c.is_alphanumeric() || c == '_'));
                width(&l[..start.map_or(0, |s| s + 1)])
            })
        };
        let Some(col) = code[i].then(|| name_col(&out[i])).flatten() else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        while j < out.len() && code[j] && name_col(&out[j]) == Some(col) {
            j += 1;
        }
        // Where the fields start: after the name, and a space before a brace.
        let target = |l: &str| {
            let (end, rest) = struct_name_end(l).unwrap();
            width(&l[..end]) + usize::from(l[rest..].starts_with('{'))
        };
        let goal = (i..j).map(|k| target(&out[k])).max().unwrap_or(0);
        let fits = (i..j).all(|k| {
            let (_, rest) = struct_name_end(&out[k]).unwrap();
            let moved = goal.saturating_sub(width(&out[k][..rest]));
            cost::STRUCT_NAMES.accepts(Cost::spaces(moved))
                && width(&out[k]) + moved <= MAX_ALIGNED_WIDTH
        });
        let kinds = (i..j).map(|k| out[k][struct_name_end(&out[k]).unwrap().1..].starts_with('('));
        let mixed = kinds.clone().any(|p| p) && kinds.clone().any(|p| !p);
        if j - i > 1 && mixed && fits {
            for k in i..j {
                let (end, rest) = struct_name_end(&out[k]).unwrap();
                let pad = goal - width(&out[k][..end]);
                out[k] = format!("{}{}{}", &out[k][..end], " ".repeat(pad), &out[k][rest..]);
            }
        }
        i = j;
    }
}

/// In a list of anchored lines, `field: value ,`, consecutive values that end with the same
/// method call have it in a column of its own (decided, `err_ctx`): `addr.id()   .into() ,` /
/// `addr.name() .into() ,`. Not statements: `sum_thread.stop();`. The commas are aligned again
/// afterwards.
fn align_call_columns(out: &mut [String], code: &[bool], split: &[Option<usize>]) {
    // For each line: the anchor column, the value and its last call, `.into()`.
    let calls: Vec<Option<(usize, String, String)>> = (0..out.len())
        .map(|k| {
            let at = split[k].filter(|_| code[k])?;
            let value = out[k].trim_end().get(at..)?.strip_suffix(',')?.trim_end();
            let dot = crate::align_columns::last_call(value)?;
            Some((at, value.to_owned(), value[dot..].to_owned()))
        })
        .collect();
    let mut i = 0;
    while i < out.len() {
        let Some((at, _, call)) = calls[i].clone() else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        while calls
            .get(j)
            .and_then(Option::as_ref)
            .is_some_and(|(a, _, c)| *a == at && *c == call)
        {
            j += 1;
        }
        if j - i >= 2 {
            let values: Vec<String> = (i..j)
                .map(|k| calls[k].as_ref().unwrap().1.clone())
                .collect();
            if let Some(new) = crate::align_columns::common_call(&values) {
                for (k, v) in (i..j).zip(new) {
                    out[k] = format!("{}{v} ,", &out[k][..at]);
                }
            }
        }
        i = j;
    }
}

/// A chain with one call per line, some of whose calls are aligned already, has the `(` of all
/// its calls in one column, also across calls with other arguments or none, in parts that need at
/// most `cost::CHAIN_NAMES` spaces (decided). A chain with no aligned calls stays as it is
/// (corpus):
///
/// ```text
/// command
///
///    .args         ( args )
///    .current_dir  ( dir  )
///    .env_clear    ()
///    .process_group(0);
/// ```
fn align_chain_parens(out: &mut [String], code: &[bool]) {
    let indent = |l: &str| l.len() - l.trim_start().len();
    // The end of the method name (after `.`) and where its `(` is.
    let call = |l: &str| -> Option<(usize, usize)> {
        let t = l.trim_start();
        let rest = t.strip_prefix('.')?;
        let name = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|&n| n > 0)?;
        let after = &rest[name..];
        let open = after.len() - after.trim_start_matches(' ').len();
        after[open..].starts_with('(').then(|| {
            let start = indent(l) + 1;
            (start + name, start + name + open)
        })
    };
    let mut i = 0;
    while i < out.len() {
        if !code[i] || call(&out[i]).is_none() {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        // Lines of a call's arguments are deeper: they belong to that call.
        let mut rows = vec![i];
        while j < out.len() && code[j] && !out[j].trim().is_empty() {
            if indent(&out[j]) > indent(&out[i]) {
                j += 1;
                continue;
            }
            if indent(&out[j]) == indent(&out[i]) && call(&out[j]).is_some() {
                rows.push(j);
                j += 1;
                continue;
            }
            break;
        }
        let names: Vec<usize> = rows.iter().map(|&k| call(&out[k]).unwrap().0).collect();
        let opens: Vec<usize> = rows.iter().map(|&k| call(&out[k]).unwrap().1).collect();
        // Only when some calls already line up: a chain written tight stays tight.
        let padded = names.iter().zip(&opens).any(|(n, o)| o > n);
        if rows.len() >= 2 && padded {
            for (start, end) in spread_parts(&names, cost::CHAIN_NAMES) {
                if end - start < 2 {
                    continue;
                }
                let col = opens[start..end].iter().max().copied().unwrap_or(0);
                for k in start..end {
                    let line = &out[rows[k]];
                    let (name, open) = (names[k], opens[k]);
                    let gap = " ".repeat(col - name);
                    out[rows[k]] = format!("{}{gap}{}", &line[..name], &line[open..]);
                }
            }
            align_chain_closers(out, &rows);
        }
        i = j;
    }
}

/// Consecutive `let` statements that bind tuples of as many names have their `,` and `)` aligned,
/// like tuples in match patterns, when that makes them at most `cost::LET_TUPLES` wider (decided;
/// aligning more components is worth a few spaces when the structure is the same):
///
/// ```text
/// let (failing, _  ) = notifier( &f, true  ) ;
/// let (notify , out) = notifier( &f, false ) ;
/// ```
fn align_let_tuples(lines: &mut [String], candidates: &[Option<Candidate>], tab: usize) {
    // The tuple of a `let` and the number of its items.
    let tuple = |c: &Candidate| -> Option<(String, usize)> {
        let pat = c.left.strip_prefix("let ")?;
        if c.anchor != Anchor::Eq || !pat.starts_with('(') || !pat.ends_with(')') {
            return None;
        }
        let close = crate::align_columns::matching_close(pat, 0)?;
        (close == pat.len() - 1).then(|| (pat.to_owned(), pat.matches(',').count()))
    };
    let mut i = 0;
    while i < candidates.len() {
        let Some((c, (_, n))) = candidates[i].as_ref().and_then(|c| Some((c, tuple(c)?))) else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        while let Some(Some(d)) = candidates.get(j) {
            let same = d.line == c.line + (j - i)
                && d.indent == c.indent
                && tuple(d).is_some_and(|(_, m)| m == n);
            if !same {
                break;
            }
            j += 1;
        }
        if j - i >= 2 {
            let mut pats: Vec<String> = (i..j)
                .map(|k| tuple(candidates[k].as_ref().unwrap()).unwrap().0)
                .collect();
            let tight = pats.iter().all(|p| !p.starts_with("( "));
            let before = pats.iter().map(|p| width(p)).max().unwrap_or(0);
            let written = pats.clone();
            crate::align_columns::align_patterns(&mut pats, tab);
            // A tight tuple stays tight: `(failing, _  )`, not `( failing, _   )`.
            if tight {
                for p in &mut pats {
                    if let Some(inner) = p.strip_prefix("( ").and_then(|p| p.strip_suffix(" )")) {
                        *p = format!("({inner})");
                    }
                }
            }
            // Only when it is cheap: the patterns get at most `cost::LET_TUPLES` wider (decided).
            let after = pats.iter().map(|p| width(p)).max().unwrap_or(0);
            if !cost::LET_TUPLES.accepts(Cost::spaces(after.saturating_sub(before))) {
                pats = written;
            }
            for (k, pat) in (i..j).zip(pats) {
                let c = candidates[k].as_ref().unwrap();
                let rest = &lines[c.line][c.indent.len() + c.left.len()..];
                lines[c.line] = format!("{}let {pat}{rest}", c.indent);
            }
        }
        i = j;
    }
}

/// The calls of a chain whose `(` are aligned have their closing `)` in one column too, when the
/// call ends on its line, `.stdin( input )?;` (decided). A widest line that would move the
/// others by more than `cost::CHAIN_CLOSER_OUTLIER` stays out, as many lines moved for one is a
/// high cost (decided): `.envs( env.iter().map( |(k, v)| (k, v) ) )` among `.env( "PATH", PATH )`.
fn align_chain_closers(out: &mut [String], rows: &[usize]) {
    // For each row: where its content ends and where its `)` is, for a spaced call that ends on
    // its line followed by nothing but `?` and `;`.
    let closer = |l: &str| -> Option<(usize, usize)> {
        let open = l.find('(')?;
        if !l[open + 1..].starts_with(' ') {
            return None;
        }
        let close = crate::align_columns::matching_close(l, open)?;
        let tail = l[close + 1..].trim_end();
        if !tail.chars().all(|c| c == '?' || c == ';') {
            return None;
        }
        Some((l[..close].trim_end().len(), close))
    };
    let mut cands: Vec<(usize, usize, usize, usize)> = rows
        .iter()
        .filter_map(|&r| {
            let (end, close) = closer(&out[r])?;
            Some((r, end, close, out[r][..end].chars().count() + 1))
        })
        .collect();
    // Leave out the widest lines while they cost the others more than `cost::CHAIN_CLOSER_OUTLIER`.
    cands.sort_by_key(|c| std::cmp::Reverse(c.3));
    let outlier = |c: &[(usize, usize, usize, usize)]| Cost::spaces(c[0].3 - c[1].3);
    while cands.len() >= 2 && !cost::CHAIN_CLOSER_OUTLIER.accepts(outlier(&cands)) {
        cands.remove(0);
    }
    let Some(col) = cands.first().map(|c| c.3) else {
        return;
    };
    // A line far left of the column keeps its own `)`, and so does a line whose `)` is right of
    // it already, aligned with a wider line: alignment only adds spaces.
    cands.retain(|&(r, _, close, w)| {
        cost::CHAIN_CLOSER.accepts(Cost::spaces(col - w)) && out[r][..close].chars().count() <= col
    });
    if cands.len() < 2 {
        return;
    }
    for (r, end, close, w) in cands {
        let line = &out[r];
        let gap = " ".repeat(col - w + 1);
        out[r] = format!("{}{gap}{}", &line[..end], &line[close..]);
    }
}

/// Consecutive `let` statements whose `=` are aligned, when some of them have their `;` aligned
/// (` ;`), have all their `;` aligned, in parts that need at most `cost::LET_SEMICOLONS` spaces
/// (decided): `let f             = Fixture::new()          ;` /
/// `let (notify, out) = notifier( &f, false ) ;`. Groups with no aligned `;` stay as they are, and
/// a group whose lines all end in the same column has tight `;`.
fn align_let_semicolons(out: &mut [String], code: &[bool], split: &[Option<usize>]) {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let is_let = |out: &[String], k: usize| {
        let t = out[k].trim();
        code[k] && split[k].is_some() && t.starts_with("let ") && t.ends_with(';')
    };
    let mut i = 0;
    while i < out.len() {
        if !is_let(out, i) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < out.len()
            && is_let(out, j)
            && indent(&out[j]) == indent(&out[i])
            && split[j] == split[i]
        {
            j += 1;
        }
        if j - i >= 2 && (i..j).any(|k| out[k].trim_end().ends_with(" ;")) {
            let body = |l: &str| l.trim_end()[..l.trim_end().len() - 1].trim_end().to_owned();
            let widths: Vec<usize> = (i..j).map(|k| width(&body(&out[k]))).collect();
            // At most `cost::LET_SEMICOLONS`: a short value next to long ones keeps its `;`
            // (decided).
            for (start, end) in spread_parts(&widths, cost::LET_SEMICOLONS) {
                if end - start < 2 {
                    continue;
                }
                let col = widths[start..end].iter().max().copied().unwrap_or(0);
                // When every line ends in the same column, the `;` lines up nothing: it stays
                // tight, like after a call statement (decided): `.expect( "load" );`.
                let ragged = widths[start..end].iter().any(|&w| w < col);
                let semi = if ragged { " ;" } else { ";" };
                for line in &mut out[i + start..i + end] {
                    let b = body(line);
                    *line = format!("{b}{}{semi}", " ".repeat(col - width(&b)));
                }
            }
        }
        i = j;
    }
}

/// A `where` clause the `where` layout did not write (in a macro body, written by hand):
/// `where  S : Bound,` and the bounds on the lines below it. Their commas are aligned and a `+`
/// left before a comma is removed (decided, `service_map_macro.rs`).
fn align_written_where(out: &mut [String], code: &[bool], tab: usize) {
    let mut i = 0;
    while i < out.len() {
        let t = out[i].trim();
        if !(code[i] && t.starts_with("where ") && t.ends_with(',') && !t.contains("//")) {
            i += 1;
            continue;
        }
        // The bounds below are indented with the same tabs as `where` and then spaces, so they
        // align at any tab width (smart tabs).
        let tabs = &out[i][..out[i].len() - out[i].trim_start_matches('\t').len()];
        let mut j = i + 1;
        while j < out.len() && code[j] && {
            let l = out[j].trim_end();
            let rest = l.strip_prefix(tabs).unwrap_or("\t");
            !l.trim().is_empty()
                && l.ends_with(',')
                && rest.starts_with(' ')
                && !rest.trim_start_matches(' ').starts_with('\t')
                && !l.contains("//")
        } {
            j += 1;
        }
        if j - i >= 2 {
            let body = |l: &str| {
                let b = l.trim_end().strip_suffix(',').unwrap_or(l).trim_end();
                b.strip_suffix('+').unwrap_or(b).trim_end().to_owned()
            };
            let bodies: Vec<String> = (i..j).map(|k| body(&out[k])).collect();
            let w = bodies
                .iter()
                .map(|b| display_width(b, tab))
                .max()
                .unwrap_or(0);
            for (k, b) in (i..j).zip(bodies) {
                out[k] = format!("{b}{} ,", " ".repeat(w - display_width(&b, tab)));
            }
        }
        i = j;
    }
}

/// Consecutive lines with the same indentation that end with an aligned comma (` ,`, like the
/// arguments of a vertical call) have their commas aligned again, after the anchors moved them.
fn realign_commas(out: &mut [String], code: &[bool]) {
    let ends_aligned = |l: &str| l.ends_with(" ,") && !l.trim_start().starts_with("//");
    let mut i = 0;
    while i < out.len() {
        let indent = |l: &str| l.len() - l.trim_start().len();
        let mut j = i;
        while j < out.len()
            && code[j]
            && ends_aligned(&out[j])
            && indent(&out[j]) == indent(&out[i])
        {
            j += 1;
        }
        if j - i >= 2 {
            let body = |l: &str| l[..l.len() - 1].trim_end().to_owned();
            let widths: Vec<usize> = (i..j).map(|k| width(&body(&out[k]))).collect();
            for (start, end) in spread_parts(&widths, cost::REALIGNED_COMMAS) {
                let col = widths[start..end].iter().max().copied().unwrap_or(0);
                for line in &mut out[i + start..i + end] {
                    let b = body(line);
                    *line = if end - start == 1 {
                        // Aligned with no other line: no space.
                        format!("{b},")
                    } else {
                        format!("{b}{} ,", " ".repeat(col - width(&b)))
                    };
                }
            }
        }
        i = j.max(i + 1);
    }
}

/// Splits consecutive widths into parts that `rule` accepts padding to their widest.
pub(crate) fn spread_parts(widths: &[usize], rule: cost::Rule) -> Vec<(usize, usize)> {
    let mut parts = Vec::new();
    let mut start = 0;
    while start < widths.len() {
        let (mut lo, mut hi) = (widths[start], widths[start]);
        let mut end = start + 1;
        while end < widths.len() {
            let (l, h) = (lo.min(widths[end]), hi.max(widths[end]));
            if !rule.accepts(Cost::of([l, h])) {
                break;
            }
            (lo, hi) = (l, h);
            end += 1;
        }
        parts.push((start, end));
        start = end;
    }
    // The line at a split goes with the side whose neighbour is closer in width, so the similar
    // lines align and the outlier stands alone, not the other way round.
    let fits = |s: usize, e: usize| rule.accepts(Cost::of(widths[s..e].iter().copied()));
    for k in 1..parts.len() {
        let ((s, e), (_, f)) = (parts[k - 1], parts[k]);
        if e - s < 2 {
            continue;
        }
        let w = widths[e - 1];
        if w.abs_diff(widths[e]) < w.abs_diff(widths[e - 2]) && fits(e - 1, f) {
            parts[k - 1].1 = e - 1;
            parts[k].0 = e - 1;
        }
    }
    parts
}

/// A one-line `mod` or `use` item: `pub mod peer ;`, `use call :: { Call } ;`.
struct RunItem {
    indent: String,
    vis: String,
    /// `mod` or `use`.
    keyword: &'static str,
    /// The module name, or the path of a `use` before its last `::`.
    path: String,
    /// What follows the last `::` of a `use`.
    rest: Option<String>,
}

/// Parses a line as a one-line `mod x;` or `use path::rest;` item.
fn run_item(line: &str) -> Option<RunItem> {
    let body = line.trim_start_matches(['\t', ' ']);
    let indent = line[..line.len() - body.len()].to_owned();
    let (vis, body) = if let Some(after) = body.strip_prefix("pub(") {
        let close = after.find(')')?;
        (&body[..4 + close + 1], &after[close + 1..])
    } else if let Some(after) = body.strip_prefix("pub ") {
        ("pub", after)
    } else {
        ("", body)
    };
    let body = body.trim_start();
    let (keyword, body) = if let Some(b) = body.strip_prefix("mod ") {
        ("mod", b)
    } else if let Some(b) = body.strip_prefix("use ") {
        ("use", b)
    } else {
        return None;
    };
    let body = body.trim_end().strip_suffix(';')?.trim();
    if body.contains("//") || body.contains("/*") || body.contains('"') {
        return None;
    }
    let ident = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_');
    if keyword == "mod" {
        return ident(body).then(|| RunItem {
            indent,
            vis: vis.to_owned(),
            keyword,
            path: body.to_owned(),
            rest: None,
        });
    }
    // The path up to the last `::` outside braces, and what follows.
    let split_path = |body: &str| -> Option<(String, String)> {
        let mut depth = 0i32;
        let mut split = None;
        let b = body.as_bytes();
        for i in 0..b.len() {
            match b[i] {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                b':' if depth == 0 && b.get(i + 1) == Some(&b':') => split = Some(i),
                _ => {}
            }
        }
        let (path, rest) = (body[..split?].trim(), body[split? + 2..].trim());
        (depth == 0 && !path.is_empty() && !rest.is_empty())
            .then(|| (path.to_owned(), rest.to_owned()))
    };
    let (mut path, mut rest) = split_path(body)?;
    // Braces around a single item are removed, as in `use` blocks: `crate::{ import::* }` →
    // `crate::import :: *` (not `{ self }`).
    loop {
        let Some(inner) = rest.strip_prefix('{').and_then(|r| r.strip_suffix('}')) else {
            break;
        };
        let inner = inner.trim();
        if inner.is_empty() {
            return None;
        }
        if top_level_commas(inner) > 0 || inner == "self" || inner.starts_with("self ") {
            // A list is `{ … }`: tight braces are spaced like the others.
            rest = format!("{{ {inner} }}");
            break;
        }
        (path, rest) = split_path(&format!("{path}::{inner}"))?;
    }
    Some(RunItem {
        indent,
        vis: vis.to_owned(),
        keyword,
        path: path
            .replace(" :: ", "::")
            .replace(" ::", "::")
            .replace(":: ", "::"),
        rest: Some(rest),
    })
}

/// The number of commas outside nested braces.
fn top_level_commas(s: &str) -> usize {
    let mut depth = 0i32;
    s.chars()
        .filter(|&c| {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            c == ',' && depth == 0
        })
        .count()
}

/// Lays out runs of consecutive one-line `mod` or `use` items with the same indentation, and
/// marks them as written. The keywords line up, a missing visibility padded before them
/// (decided): `pub mod peer ;` / `    mod relay_map ;`. The `;` of `mod` items lines up, and `use`
/// items are in `path :: rest ;` columns, like the rows of a `use` block.
fn layout_item_runs(lines: &mut [String], written: &mut [bool]) {
    let mut state = State::Code;
    let items: Vec<Option<RunItem>> = lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let start = state;
            scan(line, &mut state);
            let code = start == State::Code && state == State::Code && !written[i];
            if code { run_item(line) } else { None }
        })
        .collect();
    let mut i = 0;
    while i < items.len() {
        let Some(first) = &items[i] else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        while let Some(Some(it)) = items.get(j) {
            if it.indent != first.indent || it.keyword != first.keyword {
                break;
            }
            j += 1;
        }
        if j - i >= 2 {
            let run: Vec<&RunItem> = items[i..j].iter().flatten().collect();
            for (k, text) in layout_run(&run).into_iter().enumerate() {
                lines[i + k] = text;
                written[i + k] = true;
            }
        }
        i = j;
    }
}

/// The lines of a run of `RunItem`s.
fn layout_run(run: &[&RunItem]) -> Vec<String> {
    let w = |s: &str| s.chars().count();
    let vis_w = run.iter().map(|it| w(&it.vis)).max().unwrap_or(0);
    let heads: Vec<String> = run
        .iter()
        .map(|it| {
            let vis = if vis_w == 0 {
                String::new()
            } else {
                format!("{}{} ", " ".repeat(vis_w - w(&it.vis)), it.vis)
            };
            format!("{}{vis}{} ", it.indent, it.keyword)
        })
        .collect();
    let mut out: Vec<String> = Vec::with_capacity(run.len());
    let paths: Vec<usize> = run.iter().map(|it| w(&it.path)).collect();
    for (s, e) in spread_parts(&paths, cost::ITEM_PATHS) {
        let path_w = paths[s..e].iter().copied().max().unwrap_or(0);
        // A list's `}` lines up with those of the other lists, the padding inside its braces.
        let is_list = |it: &RunItem| it.rest.as_deref().is_some_and(|r| r.starts_with('{'));
        let list_w = run[s..e]
            .iter()
            .filter(|it| is_list(it))
            .map(|it| w(it.rest.as_deref().unwrap_or("")))
            .max()
            .unwrap_or(0);
        let rests: Vec<String> = run[s..e]
            .iter()
            .map(|it| match it.rest.as_deref() {
                Some(r) if is_list(it) => {
                    let inner = r.strip_suffix(" }").unwrap_or(r);
                    format!("{inner}{} }}", " ".repeat(list_w - w(r)))
                }
                Some(r) => r.to_owned(),
                None => String::new(),
            })
            .collect();
        // Then the `;` lines up, in parts like other terminators.
        let rest_ws: Vec<usize> = rests.iter().map(|r| w(r)).collect();
        let mut rest_w = vec![0; e - s];
        for (rs, re) in spread_parts(&rest_ws, cost::ITEM_SEMICOLONS) {
            let m = rest_ws[rs..re].iter().copied().max().unwrap_or(0);
            rest_w[rs..re].fill(m);
        }
        for k in s..e {
            let it = run[k];
            let pad = " ".repeat(path_w - paths[k]);
            let rest = &rests[k - s];
            out.push(match &it.rest {
                None => format!("{}{}{pad} ;", heads[k], it.path),
                Some(_) => {
                    let extra = " ".repeat(rest_w[k - s] - w(rest));
                    format!("{}{}{pad} :: {rest}{extra} ;", heads[k], it.path)
                }
            });
        }
    }
    out
}

/// Marks the inside of `use` blocks (form C, `use_aligned_block`) as written: they are aligned
/// when formatting the `use`.
fn skip_use_blocks(lines: &[&str], mut written: Vec<bool>) -> Vec<bool> {
    let mut i = 0;
    while i + 1 < lines.len() {
        let header = lines[i].trim();
        let is_use = header == "use" || (header.ends_with(" use") && header.starts_with("pub"));
        if is_use && lines[i + 1].trim() == "{" {
            let indent = &lines[i][..lines[i].len() - lines[i].trim_start().len()];
            let mut j = i + 1;
            while j < lines.len() && !(lines[j].trim() == "};" && lines[j].starts_with(indent)) {
                written[j] = true;
                j += 1;
            }
            i = j;
        }
        i += 1;
    }
    written
}

/// Consecutive lines with the same anchor and indentation (that the anchor pass aligns) whose
/// right sides start alike: a generic bracket in the common start is spaced on every line when it
/// is on one, so the lines keep lining up: `Box< dyn FnOnce() -> R + Send >` / `Box< dyn Fn() >`.
fn harmonize_generic_groups(lines: &mut [String], candidates: &[Option<Candidate>]) {
    let mut i = 0;
    while i < candidates.len() {
        let Some(first) = &candidates[i] else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        while let Some(Some(c)) = candidates.get(j) {
            if c.line != j || c.indent != first.indent || c.anchor != first.anchor {
                break;
            }
            j += 1;
        }
        // Runs of lines whose right sides start with the same word: `Box` / `Box`, not `Vec`.
        let word = |k: usize| {
            let r = candidates[k].as_ref().unwrap().right.trim_start();
            let end = r.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'));
            r[..end.unwrap_or(r.len())].to_owned()
        };
        let mut a = i;
        while a < j {
            let mut b = a + 1;
            while b < j && word(b) == word(a) && !word(a).is_empty() {
                b += 1;
            }
            let mut rights: Vec<String> = (a..b)
                .map(|k| candidates[k].as_ref().unwrap().right.clone())
                .collect();
            if b - a >= 2 && harmonize_generics(&mut rights) {
                for (k, right) in (a..b).zip(rights) {
                    let old = &candidates[k].as_ref().unwrap().right;
                    let head = lines[k].len() - old.len();
                    lines[k] = format!("{}{right}", &lines[k][..head]);
                }
            }
            a = b;
        }
        i = j;
    }
}

/// See `harmonize_generic_groups`. Returns whether a right side changed.
fn harmonize_generics(rights: &mut [String]) -> bool {
    // The code characters of a line, with their byte offsets, outside string literals.
    let code = |s: &str| -> Vec<(usize, char)> {
        let mut out = Vec::new();
        let mut in_str = false;
        let mut escaped = false;
        for (i, c) in s.char_indices() {
            if in_str {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    in_str = false;
                }
                out.push((i, '"'));
                continue;
            }
            if c == '"' {
                in_str = true;
            }
            if !c.is_whitespace() {
                out.push((i, c));
            }
        }
        out
    };
    let mut changed = false;
    // Each round spaces one bracket, then the lines are read again.
    for _ in 0..16 {
        let chars: Vec<Vec<(usize, char)>> = rights.iter().map(|r| code(r)).collect();
        let common = (0..)
            .take_while(|&k| {
                chars[0].get(k).is_some_and(|&(_, c)| {
                    chars.iter().all(|l| l.get(k).map(|&(_, d)| d) == Some(c))
                })
            })
            .count();
        let spaced_after = |l: usize, k: usize| {
            let (at, _) = chars[l][k];
            rights[l][at + 1..].starts_with(' ')
        };
        let generic_open = |l: usize, k: usize| {
            k > 0 && chars[l][k].1 == '<' && {
                let p = chars[l][k - 1].1;
                p.is_alphanumeric() || p == '_'
            }
        };
        let found = (0..common).find(|&k| {
            generic_open(0, k)
                && (0..rights.len()).any(|l| spaced_after(l, k))
                && (0..rights.len()).any(|l| !spaced_after(l, k))
        });
        let Some(k) = found else {
            break;
        };
        let tight: Vec<usize> = (0..rights.len()).filter(|&l| !spaced_after(l, k)).collect();
        for l in tight {
            // The matching `>`, not the `>` of `->` or `=>`.
            let mut depth = 0;
            let mut close = None;
            for m in k..chars[l].len() {
                let (at, c) = chars[l][m];
                let arrow =
                    c == '>' && at > 0 && matches!(rights[l].as_bytes()[at - 1], b'-' | b'=');
                match c {
                    '<' => depth += 1,
                    '>' if !arrow => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(at);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let Some(close) = close else {
                return changed;
            };
            let open = chars[l][k].0;
            let r = &rights[l];
            let before_close = if r[..close].ends_with(' ') { "" } else { " " };
            rights[l] = format!(
                "{}< {}{before_close}{}",
                &r[..open],
                &r[open + 1..close],
                &r[close..]
            );
            changed = true;
        }
    }
    changed
}

/// Whether `c` joins the anchor group: `cost::ANCHOR`, and for match arms `cost::ARM`.
fn anchor_cost_ok(group: &[&Candidate], c: &Candidate, last: &Candidate) -> bool {
    let widths = group.iter().map(|g| width(&g.left)).chain([width(&c.left)]);
    let cost = Cost::of(widths).same_form(same_form(&last.right, &c.right));
    let rule = if c.anchor == Anchor::FatArrow {
        cost::ARM
    } else {
        cost::ANCHOR
    };
    rule.accepts(cost)
}

/// Whether two pieces of code have the same form: the same tokens once names and literals are
/// replaced by `_`: `WireType::IncomingSend ,` and `WireType::IncomingCall ,`.
fn same_form(a: &str, b: &str) -> bool {
    let form = |s: &str| {
        let mut out = String::new();
        let mut in_word = false;
        let mut in_str = false;
        let mut prev = ' ';
        for ch in s.chars() {
            // A string literal is one name, whatever it holds: `"{name} {version}"`.
            if in_str {
                in_str = !(ch == '"' && prev != '\\');
                prev = ch;
                continue;
            }
            prev = ch;
            if ch.is_whitespace() {
                continue;
            }
            let word = ch.is_alphanumeric() || ch == '_' || ch == '"';
            in_str = ch == '"';
            if word && !in_word {
                out.push('_');
            } else if !word {
                out.push(ch);
            }
            in_word = word && !in_str;
        }
        out
    };
    form(a) == form(b)
}

fn width(s: &str) -> usize {
    s.chars().count()
}

/// The width of a line on screen, with a tab as `tab` columns (`tab_spaces`).
pub(crate) fn display_width(s: &str, tab: usize) -> usize {
    s.chars().map(|c| if c == '\t' { tab } else { 1 }).sum()
}

/// The same indentation, or a `mut ` that fills the difference, as in hand-aligned parameters:
/// `→    msg     :` / `→mut ctx     :`.
/// Only spaces may differ, so the lines align at any tab width (smart tabs).
fn same_indent(a: &Candidate, b: &Candidate) -> bool {
    if a.indent == b.indent {
        return true;
    }
    let split = |s: &str| {
        let rest = s.trim_start_matches('\t');
        (s.len() - rest.len(), rest.to_owned())
    };
    let ((ta, ra), (tb, rb)) = (split(&a.indent), split(&b.indent));
    let spaces = |r: &str| r.chars().all(|c| c == ' ');
    if ta != tb || !spaces(&ra) || !spaces(&rb) {
        return false;
    }
    let shifted =
        |x: &Candidate, rx: &str, ry: &str| x.left.starts_with("mut ") && rx.len() + 4 == ry.len();
    shifted(a, &ra, &rb) || shifted(b, &rb, &ra)
}

fn apply(group: &[&Candidate], out: &mut [String], anchored: &mut [bool], tab: usize) {
    // Shorthand fields only count next to `name: value` lines.
    if group.len() < 2 || group.iter().all(|c| c.shorthand) {
        return;
    }
    // The patterns of match arms are aligned in columns too:
    // `InnerBh::AsyncStd   ( handle ) =>` / `InnerBh::AsyncGlobal( task   ) =>`.
    let mut lefts: Vec<String> = group.iter().map(|c| c.left.clone()).collect();
    if group[0].anchor == Anchor::FatArrow {
        crate::align_columns::align_patterns(&mut lefts, tab);
    }
    // In aligned `let`s, `mut` has a column of its own, so the names line up (decided):
    // `let     client` / `let mut framed`.
    let lets = lefts.iter().all(|l| l.starts_with("let "));
    if group[0].anchor == Anchor::Eq && lets && lefts.iter().any(|l| l.starts_with("let mut ")) {
        for l in lefts.iter_mut().filter(|l| !l.starts_with("let mut ")) {
            *l = format!("let     {}", l["let ".len()..].trim_start());
        }
    }
    // The column of the anchor counts the indentation, which may differ by a `mut `.
    let end = |c: &Candidate, left: &str| display_width(&c.indent, tab) + width(left);
    let col = group
        .iter()
        .zip(&lefts)
        .map(|(c, l)| end(c, l))
        .max()
        .unwrap_or(0);
    let lines: Vec<String> = group
        .iter()
        .zip(&lefts)
        .map(|(c, left)| {
            let pad = " ".repeat(col - end(c, left));
            match c.anchor {
                Anchor::Colon => format!("{}{}{pad}:{}", c.indent, left, c.right),
                Anchor::Eq => format!("{}{}{pad} ={}", c.indent, left, c.right),
                Anchor::FatArrow => format!("{}{}{pad} =>{}", c.indent, left, c.right),
            }
        })
        .collect();
    let too_wide = lines
        .iter()
        .any(|l| display_width(l, tab) > MAX_ALIGNED_WIDTH);
    if too_wide {
        return;
    }
    for (c, line) in group.iter().zip(lines) {
        if c.shorthand {
            continue;
        }
        anchored[c.line] = line != out[c.line];
        out[c.line] = line;
    }
}

/// A shorthand field of a struct literal or pattern: `buffer_size,`.
fn shorthand_field(i: usize, line: &str) -> Option<Candidate> {
    let code = line.trim_start_matches(['\t', ' ']);
    let name = code.trim_end().strip_suffix(',')?.trim_end();
    let is_name = name.starts_with(|c: char| c.is_lowercase() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    is_name.then(|| Candidate {
        line: i,
        indent: line[..line.len() - code.len()].to_owned(),
        left: name.to_owned(),
        anchor: Anchor::Colon,
        right: String::new(),
        shorthand: true,
    })
}

fn candidate(i: usize, line: &str, (at, anchor): (usize, Anchor)) -> Option<Candidate> {
    let code = line.trim_start_matches(['\t', ' ']);
    let indent = &line[..line.len() - code.len()];
    let left = line[indent.len()..at].trim_end();
    let len = match anchor {
        Anchor::FatArrow => 2,
        _ => 1,
    };
    let right = &line[at + len..];
    let first_word: String = left
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    let starts_ok = left
        .chars()
        .next()
        .map_or(false, |c| c.is_alphanumeric() || "_(*&[<\"'-".contains(c))
        || (left.starts_with("#[") && is_inline_attr(code));
    if left.is_empty() || !starts_ok || SKIP_KEYWORDS.contains(&first_word.as_str()) {
        return None;
    }
    // `=` and `=>` are written with one space on each side, `:` with one after.
    // An arm head whose block starts on the next line, `pattern =>`, only joins a group as a lone
    // line after a blank one.
    let head = anchor == Anchor::FatArrow && right.trim().is_empty();
    let spaced = match anchor {
        Anchor::Colon => right.starts_with(' '),
        _ => (right.starts_with(' ') || head) && line[..at].ends_with(' '),
    };
    if !spaced {
        return None;
    }
    Some(Candidate {
        line: i,
        indent: indent.to_owned(),
        left: left.to_owned(),
        anchor,
        right: right.to_owned(),
        shorthand: false,
    })
}

/// Scans a line, updating the lexer state. Returns the first anchor outside delimiters, if the
/// line starts in code.
/// Whether a line is an attribute followed by its item.
pub(crate) fn is_inline_attr(line: &str) -> bool {
    inline_attr(line).is_some()
}

/// Attributes that always stay on the line of their `fn`, like a keyword.
pub(crate) const INLINE_ATTRS: &[&str] = &["async_fn", "async_fn_local", "async_fn_nosend"];

/// An attribute on the line of its item: `#[ cfg( … ) ] mod testsuite;`. The name of the
/// attribute and what follows it.
pub(crate) fn inline_attr(line: &str) -> Option<(&str, &str)> {
    let code = line.trim_start_matches([' ', '\t']);
    let body = code.strip_prefix("#[")?;
    let mut depth = 1;
    let mut in_str = false;
    let mut prev = ' ';
    let mut end = None;
    for (k, c) in body.char_indices() {
        match c {
            '"' if prev != '\\' => in_str = !in_str,
            '[' if !in_str => depth += 1,
            ']' if !in_str => {
                depth -= 1;
                if depth == 0 {
                    end = Some(k);
                    break;
                }
            }
            _ => {}
        }
        prev = c;
    }
    let rest = body[end? + 1..].trim();
    if rest.is_empty() || rest.starts_with("//") || rest.starts_with("#[") {
        return None;
    }
    let name = body.trim_start();
    let name = &name[..name
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(name.len())];
    Some((name, rest))
}

/// Structural formatting (`one_line_attributes`): formatting puts a single attribute on its item's
/// line. It stays there for the `INLINE_ATTRS`, and when the item takes one line and a neighbouring
/// line is the same kind (same indentation and attribute, also one line), so they align:
///
/// ```text
/// #[ cfg( feature = "async_std"    ) ] InnerBh::AsyncStd   ( handle ) => …,
/// #[ cfg( feature = "async_global" ) ] InnerBh::AsyncGlobal( task   ) => …,
/// ```
///
/// Otherwise it goes on its own line, followed by `//` with `attribute_separator_lines`.
fn layout_inline_attrs(text: &mut String, config: &Config) {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut state = State::Code;
    let mut code = Vec::with_capacity(lines.len());
    for line in &lines {
        let start = state;
        scan(line, &mut state);
        code.push(start == State::Code);
    }
    let indent_of = |l: &str| l.len() - l.trim_start_matches([' ', '\t']).len();
    // An attribute on a whole one-line item: it ends the item, and the next line does not
    // continue it.
    let one_line = |i: usize| -> Option<&str> {
        let (name, rest) = inline_attr(lines[i]).filter(|_| code[i])?;
        // A one-line item with braces closes them on the line: `pub struct Join { nick: String }`.
        let closed = rest.ends_with('}')
            && rest.contains('{')
            && rest.matches('{').count() == rest.matches('}').count();
        let ends = rest.ends_with(';') || rest.ends_with(',') || closed;
        let continued = lines.get(i + 1).map_or(false, |n| {
            !n.trim().is_empty() && indent_of(n) > indent_of(lines[i])
        });
        (ends && !continued).then_some(name)
    };
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let Some((name, rest)) = inline_attr(line).filter(|_| code[i]) else {
            out.push((*line).to_owned());
            continue;
        };
        let similar =
            |j: usize| one_line(j) == Some(name) && indent_of(lines[j]) == indent_of(line);
        let keep = INLINE_ATTRS.contains(&name)
            || (one_line(i).is_some()
                && ((i > 0 && similar(i - 1)) || (i + 1 < lines.len() && similar(i + 1))));
        if keep {
            out.push((*line).to_owned());
            continue;
        }
        let indent = &line[..indent_of(line)];
        let attr = line[..line.len() - rest.len()].trim_end();
        out.push(attr.to_owned());
        if config.attribute_separator_lines() {
            out.push(format!("{indent}//"));
        }
        out.push(format!("{indent}{rest}"));
    }
    *text = out.join("\n");
}

fn scan(line: &str, state: &mut State) -> Option<(usize, Anchor)> {
    let b = line.as_bytes();
    let mut depth = 0usize;
    let mut found = None;
    let mut i = 0;
    while i < b.len() {
        match *state {
            State::Str(raw) => {
                match raw {
                    None if b[i] == b'\\' => i += 1,
                    None if b[i] == b'"' => *state = State::Code,
                    Some(n) if b[i] == b'"' && line[i + 1..].starts_with(&"#".repeat(n)) => {
                        *state = State::Code;
                        i += n;
                    }
                    _ => {}
                }
                i += 1;
                continue;
            }
            State::Comment(d) => {
                if line[i..].starts_with("*/") {
                    *state = if d == 1 {
                        State::Code
                    } else {
                        State::Comment(d - 1)
                    };
                    i += 2;
                } else if line[i..].starts_with("/*") {
                    *state = State::Comment(d + 1);
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            State::Code => {}
        }
        let rest = &line[i..];
        let c = b[i];
        if rest.starts_with("//") {
            break;
        }
        if rest.starts_with("/*") {
            *state = State::Comment(1);
            i += 2;
            continue;
        }
        // Raw strings: `r"…"`, `r#"…"#`, `br"…"`.
        let ident_before = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        if !ident_before && (rest.starts_with('r') || rest.starts_with("br")) {
            let after_r = if rest.starts_with('r') { 1 } else { 2 };
            let hashes = rest[after_r..].bytes().take_while(|&h| h == b'#').count();
            if rest[after_r + hashes..].starts_with('"') {
                *state = State::Str(Some(hashes));
                i += after_r + hashes + 1;
                continue;
            }
        }
        match c {
            b'"' => *state = State::Str(None),
            // A char literal, not a lifetime: `'a'`, `'\n'`.
            b'\'' => {
                if rest.len() >= 3 && rest.as_bytes()[1] == b'\\' {
                    if let Some(end) = rest[2..].find('\'') {
                        i += end + 3;
                        continue;
                    }
                } else if let Some(ch) = rest[1..].chars().next() {
                    let after = 1 + ch.len_utf8();
                    if rest[after..].starts_with('\'') {
                        i += after + 1;
                        continue;
                    }
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ if depth == 0 && found.is_none() => {
                let prev = if i > 0 { b[i - 1] } else { b' ' };
                let next = b.get(i + 1).copied().unwrap_or(b' ');
                if c == b'=' && next == b'>' {
                    found = Some((i, Anchor::FatArrow));
                    i += 2;
                    continue;
                }
                if c == b'=' && next != b'=' && !b"=!<>+-*/%&|^.".contains(&prev) {
                    found = Some((i, Anchor::Eq));
                } else if c == b':' && next != b':' && prev != b':' {
                    found = Some((i, Anchor::Colon));
                }
            }
            _ => {}
        }
        i += 1;
    }
    found
}
