//! Structural formatting (fork only): column alignment, part of `anchor_alignment`.
//!
//! After the anchors, the columns further in the line are aligned: the text before a delimiter,
//! each argument of a list and the closing delimiters.
//!
//! ```text
//! col.insert( "Address<Ping>", Box::new(addr1.clone_box()) );
//! col.insert( "Actor1"       , Box::new(addr1            ) );
//!
//! Runtime( Rc<Runtime> ) ,
//! Handle ( Handle      ) ,
//! ```
//!
//! Which consecutive lines (same indentation) form a group:
//! - declarations: the fields and variants of a `struct`, `enum` or `union`, and `mod x;` lines;
//! - other lines when they are similar: at least `MIN_SIMILARITY` of their tokens match, in
//!   order, by exact text (calibrated on the corpus with `style/similarity_inner.py`).
//!
//! In a group, a delimiter takes the same form on every line: if one line has spaces inside it, or
//! it needs padding, all lines get spaces. A trailing `,` gets a space before it when the group is
//! padded. A trailing `;` does too in declarations, when the widths before it differ; after a
//! statement it stays against the closing delimiter.

use crate::align::{MAX_ALIGNED_WIDTH, display_width};

/// Similar lines share at least this share of their tokens, in order.
const MIN_SIMILARITY: f64 = 0.55;

/// Keywords that start lines whose columns are never aligned.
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
    "trait",
    "use",
    "unsafe",
    "async",
    "extern",
    "macro_rules",
    "type",
    "struct",
    "enum",
    "union",
];

#[derive(Clone, Debug, PartialEq)]
enum Node {
    /// Text without delimiters, as written (with its spaces).
    Atom(String),
    Group {
        open: char,
        close: char,
        spaced: bool,
        /// The comma separated items, each a sequence of nodes.
        items: Vec<Vec<Node>>,
    },
}

/// A line split into its nodes and its terminator.
struct Parsed {
    nodes: Vec<Node>,
    term: Option<char>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A field or variant of a type, or a `mod` line.
    Decl,
    Other,
}

thread_local! {
    /// Aligning patterns: enum variants line up whatever their names.
    static PATTERNS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Aligning the values of `if` / `else` branches: the cost of the padding does not count.
    static BRANCHES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Aligning like items (crate attributes, one-line impls): names may differ, as in patterns,
    /// but tight groups are aligned too.
    static LIKE_ITEMS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Aligning the bodies of match arms: variant calls may differ in name, `Ok( … )` / `Err( … )`.
    static ARM_BODIES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// How deep in groups the items being aligned are: 0 for the groups of the line itself.
    static DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether names may differ between aligned lines: patterns and like items.
fn names_free() -> bool {
    PATTERNS.with(|p| p.get()) || LIKE_ITEMS.with(|p| p.get())
}

/// Aligns the columns of patterns, one per line without indentation (the alternatives of an
/// or-pattern, the patterns of match arms): `InnerBh::AsyncStd   ( handle )` /
/// `InnerBh::AsyncGlobal( task   )`. Unlike calls, variants with different names are aligned.
pub(crate) fn align_patterns(lines: &mut [String], tab: usize) {
    let n = lines.len();
    PATTERNS.with(|p| p.set(true));
    align_columns(lines, &vec![true; n], &vec![false; n], &vec![None; n], tab);
    PATTERNS.with(|p| p.set(false));
    for l in lines.iter_mut() {
        l.truncate(l.trim_end().len());
    }
}

/// Aligns the values of `if` / `else` branches, one per line without indentation, that
/// `one_line_blocks::branches_align` found to have the same calls: every column lines up whatever
/// the padding, the structure decided it (decided, like the corpus `Ok ( ()  … ) )`).
pub(crate) fn align_branches(lines: &mut [String], tab: usize) {
    let n = lines.len();
    let was = BRANCHES.with(|b| b.replace(true));
    let was_like = LIKE_ITEMS.with(|p| p.replace(true));
    align_columns(lines, &vec![true; n], &vec![false; n], &vec![None; n], tab);
    LIKE_ITEMS.with(|p| p.set(was_like));
    BRANCHES.with(|b| b.set(was));
    for l in lines.iter_mut() {
        l.truncate(l.trim_end().len());
    }
}

/// Whether two match arm patterns have the same structure, so they can be aligned:
/// `( &Method::GET, "/" )` and `( Method::GET, "/a" )`, not `( a, b )` and `_`.
pub(crate) fn patterns_alike(a: &str, b: &str) -> bool {
    let was = PATTERNS.with(|p| p.replace(true));
    let key = |l: &str| candidate(l, None, false).and_then(|(_, _, p)| shape_key(&p.nodes));
    let alike = key(a).is_some() && key(a) == key(b);
    PATTERNS.with(|p| p.set(was));
    alike
}

/// Whether two right-hand sides (after `=` or `:`) have the same structure, with the same calls:
/// `Addr::builder( "sum" ).build();` and `Addr::builder( "log" ).build();`.
pub(crate) fn values_alike(a: &str, b: &str) -> bool {
    let key = |l: &str| {
        candidate(l, None, false).and_then(|(_, _, p)| Some((shape_key(&p.nodes)?, p.term)))
    };
    key(a).is_some() && key(a) == key(b)
}

/// Aligns the columns of `lines`. `code` marks the lines that start and end in code (not in a
/// string or comment), `anchored` the lines that anchor alignment padded.
///
/// `split` gives, for lines with an anchor, where the part after it starts: only that part is
/// aligned, and the lines of a group have their anchor in the same column.
pub(crate) fn align_columns(
    lines: &mut [String],
    code: &[bool],
    anchored: &[bool],
    split: &[Option<usize>],
    tab: usize,
) {
    let decl = decl_lines(lines);
    let mut parsed: Vec<Option<(Kind, String, Parsed)>> = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        parsed.push(if code[i] {
            candidate(line, split[i], decl[i])
        } else {
            None
        });
    }

    // Whether line `end` joins the group that starts at `start` and so far ends with `prev`.
    let joins = |start: usize, prev: usize, end: usize| {
        let (Some((kind, prefix, _)), Some((k, p, parsed_end))) = (&parsed[start], &parsed[end])
        else {
            return false;
        };
        let same_shape = || {
            let before = parsed[prev].as_ref().map(|(_, _, pp)| &pp.nodes[..]);
            let key = shape_key(&parsed_end.nodes);
            key.is_some() && before.and_then(shape_key) == key
        };
        // A line with another terminator ends the group: `.body( … )` / `.unwrap();`.
        let same_term = parsed[start].as_ref().map(|(_, _, ps)| ps.term) == Some(parsed_end.term);
        // Calls of the same function or method, a statement each: `n.set_inner_text( … );` /
        // `t.set_inner_text( … );` (decided).
        let same_call = || {
            let before = parsed[prev]
                .as_ref()
                .and_then(|(_, _, pp)| call_of(&pp.nodes));
            match (before, call_of(&parsed_end.nodes)) {
                (Some((a, n)), Some((b, m))) => n == m && (a == b || same_method(&[a, b])),
                _ => false,
            }
        };
        k == kind
            && same_term
            && width(p) == width(prefix)
            && indent_of(p) == indent_of(prefix)
            && (*kind == Kind::Decl
                || similar(&lines[prev], &lines[end])
                || same_shape()
                || same_call())
    };
    let mut groups: Vec<(usize, usize)> = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        if parsed[start].is_none() {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < lines.len() && joins(start, end - 1, end) {
            end += 1;
        }
        groups.push((start, end));
        start = end;
    }
    // A lone line after one blank line that could join the group before it.
    let lone: Vec<Option<usize>> = groups
        .iter()
        .enumerate()
        .map(|(g, &(start, end))| {
            let (s, e) = groups.get(g + 1).copied()?;
            let near = e == s + 1 && s == end + 1 && lines[end].trim().is_empty();
            (end - start >= 2 && near && joins(start, end - 1, s)).then_some(s)
        })
        .collect();

    let render = |lines: &[String], rows: &[usize]| {
        let group: Vec<&Parsed> = rows
            .iter()
            .map(|&i| &parsed[i].as_ref().unwrap().2)
            .collect();
        let prefixes: Vec<&str> = rows
            .iter()
            .map(|&i| parsed[i].as_ref().unwrap().1.as_str())
            .collect();
        let padded_before = rows.iter().any(|&i| anchored[i]);
        // Attribute lists line up whatever their names, like patterns: `deny   (` / `forbid (`.
        let attrs = rows.iter().all(|&i| {
            let l = lines[i].trim_start();
            is_attr_list(l) || is_one_line_item(l)
        });
        let kind = parsed[rows[0]].as_ref().unwrap().0;
        let arms = prefixes.iter().all(|p| p.trim_end().ends_with("=>"));
        let was = LIKE_ITEMS.with(|p| p.replace(attrs || p.get()));
        let was_arms = ARM_BODIES.with(|b| b.replace(arms));
        let rendered = render_group(&group, kind, &prefixes, padded_before, tab);
        LIKE_ITEMS.with(|p| p.set(was));
        ARM_BODIES.with(|b| b.set(was_arms));
        rendered
    };
    for (g, &(start, end)) in groups.iter().enumerate() {
        if end - start < 2 {
            continue;
        }
        let rows: Vec<usize> = (start..end).collect();
        let Some(new) = render(lines, &rows) else {
            continue;
        };
        // A lone line after one blank line takes the group's columns when it has the same shape
        // and fits in them: the group's own lines do not change.
        let lone = lone[g];
        let extended = lone.and_then(|s| {
            let mut rows = rows.clone();
            rows.push(s);
            render(lines, &rows).filter(|ext| ext[..new.len()] == new[..])
        });
        for (k, line) in new.into_iter().enumerate() {
            lines[start + k] = line;
        }
        if let (Some(s), Some(ext)) = (lone, extended) {
            lines[s] = ext.last().unwrap().clone();
        }
    }
}

/// For each line, whether it is a declaration: in the body of a `struct`, `enum` or `union`, or a
/// `mod x;` line.
fn decl_lines(lines: &[String]) -> Vec<bool> {
    let mut out = vec![false; lines.len()];
    // (indentation of the opening brace line, is a type body)
    let mut stack: Vec<(usize, bool)> = Vec::new();
    // The last line that starts an item at each indentation, skipping `where`.
    let mut headers: Vec<(usize, &str)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let code = line.trim_start_matches(['\t', ' ']);
        let indent = line.len() - code.len();
        let code = code.trim_end();
        if code.starts_with('}') {
            if let Some(&(ind, _)) = stack.last() {
                if ind == indent {
                    stack.pop();
                }
            }
        }
        let in_type = stack.last().map_or(false, |&(ind, t)| t && indent > ind);
        out[i] = in_type || is_mod_line(code) || in_params(lines, i, indent);
        if code.ends_with('{') {
            let header = if code == "{" {
                headers
                    .iter()
                    .rev()
                    .find(|&&(ind, _)| ind == indent)
                    .map_or("", |&(_, h)| h)
            } else {
                code
            };
            stack.push((indent, is_type_header(header)));
        }
        if !code.is_empty() && code != "{" && !code.starts_with("where") {
            headers.retain(|&(ind, _)| ind < indent);
            headers.push((indent, code));
        }
    }
    out
}

/// Whether line `i` is a parameter of a signature written one parameter per line:
/// `fn name` / `(` / parameters / `)`.
fn in_params(lines: &[String], i: usize, indent: usize) -> bool {
    let ind = |l: &str| l.len() - l.trim_start_matches(['\t', ' ']).len();
    let mut j = i;
    while j > 0 {
        j -= 1;
        let code = lines[j].trim();
        if ind(&lines[j]) < indent {
            return code == "(" && j > 0 && {
                let header = lines[j - 1].trim();
                header.contains("fn ") && !header.contains('(') && !header.starts_with("//")
            };
        }
        if code.is_empty() {
            return false;
        }
    }
    false
}

fn strip_vis(s: &str) -> &str {
    let s = s.trim();
    if let Some(rest) = s.strip_prefix("pub(") {
        return rest.find(')').map_or(s, |i| rest[i + 1..].trim_start());
    }
    s.strip_prefix("pub ").unwrap_or(s)
}

fn is_type_header(header: &str) -> bool {
    let h = strip_vis(header);
    ["struct ", "enum ", "union "]
        .iter()
        .any(|k| h.starts_with(k))
}

fn is_mod_line(code: &str) -> bool {
    let c = strip_vis(code);
    c.strip_prefix("mod ").map_or(false, |rest| {
        rest.strip_suffix(';').map_or(false, |name| {
            name.trim()
                .chars()
                .all(|ch| ch.is_alphanumeric() || ch == '_')
        })
    })
}

fn indent_of(s: &str) -> &str {
    &s[..s.len() - s.trim_start_matches(['\t', ' ']).len()]
}

/// The kind, the prefix that stays as it is (the indentation, or everything up to and with the
/// anchor) and the parsed rest of a line.
fn candidate(line: &str, split: Option<usize>, decl: bool) -> Option<(Kind, String, Parsed)> {
    let full = line.trim_start_matches(['\t', ' ']).trim_end();
    let code_only = outside_strings(full);
    // Crate attributes are aligned by `align::align_attr_closers`, their arguments as one unit.
    if full.is_empty()
        || full.starts_with("#![")
        || code_only.contains("//")
        || (has_closure_or_pattern_pipe(&code_only) && !closure_head_only(&code_only))
    {
        return None;
    }
    let at = split.unwrap_or(line.len() - line.trim_start_matches(['\t', ' ']).len());
    let prefix = line[..at].to_owned();
    let code = line[at..].trim_end();
    if code.trim().is_empty() {
        return None;
    }
    let first_word: String = full
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    // An attribute on its item's line is aligned with the item (`align::layout_inline_attrs`),
    // and a one-line crate attribute list with others like it: `#![ deny   ( missing_docs ) ]`.
    let inline_attr = full.starts_with("#[") && crate::align::is_inline_attr(full);
    if (full.starts_with('#') && !inline_attr && !is_attr_list(full))
        || (!decl && SKIP_KEYWORDS.contains(&first_word.as_str()) && !is_one_line_item(full))
    {
        return None;
    }
    let (body, term) = match code.chars().last() {
        Some(t @ (',' | ';')) => (&code[..code.len() - 1], Some(t)),
        _ => (code, None),
    };
    let nodes = parse_seq(body.trim_end())?;
    if nodes.is_empty() {
        return None;
    }
    let has_group = nodes.iter().any(|n| matches!(n, Node::Group { .. }));
    if !decl && !has_group {
        return None;
    }
    let kind = if decl { Kind::Decl } else { Kind::Other };
    Some((kind, prefix, Parsed { nodes, term }))
}

/// Whether `code` has a `|` that is not a binary operator: a closure `|b| …` or the end of an
/// or-pattern line. A binary `|` or `||` has an operand and a space before it and a space after
/// it: `DEFAULT | if exec { 1 } else { 0 }`.
/// A line whose only `|` are the head of one closure without a block body: `move |e| f( e );`
/// (decided: the call after it aligns like any other).
fn closure_head_only(code: &str) -> bool {
    let pipes: Vec<usize> = code.match_indices('|').map(|(k, _)| k).collect();
    let [open, close] = pipes[..] else {
        return false;
    };
    // The closure is the whole value of a `let`: `let on_submit = move |e| …`.
    let before = code[..open].trim_end();
    let before = before.strip_suffix("move").unwrap_or(before).trim_end();
    let body = code[close + 1..].trim_start();
    code.starts_with("let ")
        && before.ends_with('=')
        && !body.starts_with('{')
        && !body.contains(" if ")
        && !body.starts_with("if ")
}

fn has_closure_or_pattern_pipe(code: &str) -> bool {
    let b = code.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'|' {
            let n = if b.get(i + 1) == Some(&b'|') { 2 } else { 1 };
            let after = b.get(i + n) == Some(&b' ');
            if !(after && after_operand(&code[..i])) {
                return true;
            }
            i += n;
        } else {
            i += 1;
        }
    }
    false
}

/// Whether `before`, the code before an operator, ends with a space after an operand: `a |`, not
/// a closure's `move ||` or `( |`.
fn after_operand(before: &str) -> bool {
    let Some(t) = before.strip_suffix(' ') else {
        return false;
    };
    let word: String = t
        .chars()
        .rev()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    let keyword = ["move", "return", "in", "async", "else", "break"]
        .iter()
        .any(|k| k.chars().rev().eq(word.chars()));
    t.ends_with(|c: char| c.is_alphanumeric() || "_)]}\"'?".contains(c)) && !keyword
}

/// The code of a line with the contents of its string literals blanked out, so a `//` in a URL is
/// not taken for a comment.
fn outside_strings(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_str = false;
    let mut prev = ' ';
    for c in line.chars() {
        if c == '"' && prev != '\\' {
            in_str = !in_str;
            out.push(c);
        } else {
            out.push(if in_str { ' ' } else { c });
        }
        prev = c;
    }
    out
}

/// A one-line item that is aligned with like ones whatever its name: an impl,
/// `impl Message for Add { type Return = (); }` (`one_line_type_impls`), or a struct,
/// `#[ derive( Debug ) ] pub struct Join { pub nick: String }` (`one_line_like_structs`), or a
/// function, `async fn bob( conn: Endpoint ) { … }` (`one_line_like_fns`).
fn is_one_line_item(line: &str) -> bool {
    let mut line = line.trim_end();
    if line.starts_with("#[") {
        match crate::align::inline_attr(line) {
            Some((_, rest)) => line = rest,
            None => return false,
        }
    }
    let line = line
        .strip_prefix("pub(crate) ")
        .or_else(|| line.strip_prefix("pub "))
        .unwrap_or(line);
    let impl_ = line.starts_with("impl") && line.ends_with('}') && line.contains(" { type ");
    let struct_ = line.starts_with("struct ") && (line.ends_with('}') || line.ends_with(';'));
    let mut f = line;
    for q in ["const ", "async ", "unsafe "] {
        f = f.strip_prefix(q).unwrap_or(f);
    }
    let fn_ = f.starts_with("fn ") && line.ends_with('}');
    impl_ || struct_ || fn_
}

/// A one-line crate attribute with a flat list: `#![ deny( missing_docs ) ]`. Not the attributes
/// of an item: `#[ derive( Debug, Clone ) ]` and `#[ cfg_attr( … ) ]` are not alike.
fn is_attr_list(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("#![") else {
        return false;
    };
    let rest = rest.trim_start();
    let name_len = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    let after = rest[name_len..].trim_start();
    // A flat list: no nested `( … )` in it, so `cfg_attr( nightly, feature(doc_cfg) )` and
    // `cfg(not( … ))` stay as they are.
    let flat = after
        .strip_prefix('(')
        .map_or(false, |inner| !outside_strings(inner).contains('('));
    name_len > 0 && flat && line.trim_end().ends_with(']')
}

/// Splits code into atoms and delimiter groups. `None` for code this does not handle.
fn parse_seq(s: &str) -> Option<Vec<Node>> {
    let b = s.as_bytes();
    let mut nodes = Vec::new();
    let mut atom_start = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => i = skip_string(s, i)?,
            b'/' if s[i..].starts_with("/*") => i = skip_comment(s, i)?,
            b'\'' => i = skip_char(s, i),
            // A tight generic that ends with another one stays whole, so `>>` is never split
            // into `> >`: `Vec<Option< Sender<Event> >>`.
            b'<' if is_generic_open(b, i) && tight_nested_generic(s, i) => i = skip_generics(s, i)?,
            // Other generics are a group, so their `<` and `>` are aligned: `impl BoundsIn <Wf>`,
            // `Option< ConnID    >`.
            b'(' | b'[' | b'{' | b'<' if b[i] != b'<' || is_generic_open(b, i) => {
                let close_at = if b[i] == b'<' {
                    skip_generics(s, i)? - 1
                } else {
                    matching(s, i)?
                };
                if atom_start < i {
                    nodes.push(Node::Atom(s[atom_start..i].to_owned()));
                }
                nodes.push(parse_group(s, i, close_at)?);
                i = close_at + 1;
                atom_start = i;
            }
            b')' | b']' | b'}' => return None,
            // A binary operator starts an atom of its own, so it lines up with the same operator
            // on the other lines: `DEFAULT_FILE | if exec` / `ROOT_FILE    | if exec`.
            _ if i > atom_start && after_operand(&s[..i]) && binary_op(&s[i..]) > 0 => {
                nodes.push(Node::Atom(s[atom_start..i].to_owned()));
                atom_start = i;
                i += binary_op(&s[i..]);
            }
            _ => i += 1,
        }
    }
    if atom_start < b.len() {
        nodes.push(Node::Atom(s[atom_start..].to_owned()));
    }
    Some(nodes)
}

/// The length of the binary operator `s` starts with, followed by a space, or 0. Not `<` or `>`,
/// which may be generics, nor `=`, which other passes align.
fn binary_op(s: &str) -> usize {
    const OPS: &[&str] = &[
        "||", "&&", "==", "!=", "<=", ">=", "<<", ">>", "|", "&", "+", "-", "*", "/", "%", "^",
    ];
    OPS.iter()
        .find(|op| s.strip_prefix(**op).is_some_and(|r| r.starts_with(' ')))
        .map_or(0, |op| op.len())
}

/// Whether `atom` starts with a binary operator: an atom split off by `parse_seq`.
fn starts_with_op(atom: &str) -> bool {
    binary_op(atom) > 0
}

fn parse_group(s: &str, open_at: usize, close_at: usize) -> Option<Node> {
    let open = s[open_at..].chars().next()?;
    let close = s[close_at..].chars().next()?;
    let inner = &s[open_at + 1..close_at];
    let spaced = inner.starts_with(' ') && !inner.trim().is_empty();
    let mut items = Vec::new();
    if !inner.trim().is_empty() {
        for item in split_commas(inner)? {
            let item = item.trim();
            if item.is_empty() {
                return None;
            }
            items.push(parse_seq(item)?);
        }
    }
    Some(Node::Group {
        open,
        close,
        spaced,
        items,
    })
}

fn split_commas(s: &str) -> Option<Vec<&str>> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => i = skip_string(s, i)?,
            b'/' if s[i..].starts_with("/*") => i = skip_comment(s, i)?,
            b'\'' => i = skip_char(s, i),
            b'<' if is_generic_open(b, i) => i = skip_generics(s, i)?,
            b'(' | b'[' | b'{' => i = matching(s, i)? + 1,
            b',' => {
                out.push(&s[start..i]);
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    out.push(&s[start..]);
    Some(out)
}

/// The index after the block comment that starts at `i`: a comment is one token, like a long
/// identifier, `deny( /*missing_docs,*/ bare_trait_objects )`.
fn skip_comment(s: &str, i: usize) -> Option<usize> {
    s[i + 2..].find("*/").map(|end| i + 2 + end + 2)
}

/// The index after the string that starts at `i`.
fn skip_string(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return Some(j + 1),
            _ => j += 1,
        }
    }
    None
}

/// The index after a char literal at `i`, or after the `'` of a lifetime.
fn skip_char(s: &str, i: usize) -> usize {
    let rest = &s[i..];
    if rest.len() >= 3 && rest.as_bytes()[1] == b'\\' {
        if let Some(end) = rest[2..].find('\'') {
            return i + end + 3;
        }
    } else if let Some(ch) = rest[1..].chars().next() {
        let after = 1 + ch.len_utf8();
        if rest[after..].starts_with('\'') {
            return i + after + 1;
        }
    }
    i + 1
}

/// Whether the generics opened at `i` are tight and end with a nested generic: `<Option< T >>`.
fn tight_nested_generic(s: &str, i: usize) -> bool {
    let Some(end) = skip_generics(s, i) else {
        return false;
    };
    let inner = &s[i + 1..end - 1];
    !inner.starts_with(' ') && inner.ends_with('>')
}

/// `<` of generics: directly after a name, `::` or `>`, not a comparison or `<<`.
fn is_generic_open(b: &[u8], i: usize) -> bool {
    i > 0
        && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b':')
        && b.get(i + 1).map_or(false, |&c| c != b'=' && c != b'<')
}

/// The index after the `>` that closes the generics opened at `i`.
fn skip_generics(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut depth = 0usize;
    let mut j = i;
    while j < b.len() {
        match b[j] {
            b'<' => depth += 1,
            b'>' if j > 0 && (b[j - 1] == b'-' || b[j - 1] == b'=') => {}
            b'>' => {
                depth -= 1;
                if depth == 0 {
                    return Some(j + 1);
                }
            }
            b'"' => {
                j = skip_string(s, j)?;
                continue;
            }
            b'(' | b'[' | b'{' => {
                j = matching(s, j)? + 1;
                continue;
            }
            b')' | b']' | b'}' | b';' => return None,
            _ => {}
        }
        j += 1;
    }
    None
}

/// The index of the delimiter that closes the one at `i`, for `align::align_attr_closers`.
pub(crate) fn matching_close(s: &str, i: usize) -> Option<usize> {
    matching(s, i)
}

/// The index of the delimiter that closes the one at `i`.
fn matching(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut stack = vec![b[i]];
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'"' => {
                j = skip_string(s, j)?;
                continue;
            }
            b'/' if s[j..].starts_with("/*") => {
                j = skip_comment(s, j)?;
                continue;
            }
            b'\'' => {
                j = skip_char(s, j);
                continue;
            }
            c @ (b'(' | b'[' | b'{') => stack.push(c),
            c @ (b')' | b']' | b'}') => {
                let open = stack.pop()?;
                if !matches!((open, c), (b'(', b')') | (b'[', b']') | (b'{', b'}')) {
                    return None;
                }
                if stack.is_empty() {
                    return Some(j);
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

fn width(s: &str) -> usize {
    s.chars().count()
}

fn pad(s: &str, w: usize) -> String {
    format!("{s}{}", " ".repeat(w.saturating_sub(width(s))))
}

fn render_plain(nodes: &[Node]) -> String {
    nodes.iter().map(render_node).collect()
}

fn render_node(node: &Node) -> String {
    match node {
        Node::Atom(s) => s.clone(),
        Node::Group {
            open,
            close,
            spaced,
            items,
        } => render_group_text(*open, *close, *spaced, &items_plain(items)),
    }
}

fn items_plain(items: &[Vec<Node>]) -> Vec<String> {
    items.iter().map(|i| render_plain(i)).collect()
}

fn render_group_text(open: char, close: char, spaced: bool, items: &[String]) -> String {
    if items.is_empty() {
        return format!("{open}{close}");
    }
    let sp = if spaced { " " } else { "" };
    format!("{open}{sp}{}{sp}{close}", items.join(", "))
}

/// Aligns the runs of consecutive sequences that have the same structure, each on its own: only
/// identical tokens are aligned (`Into< Option<ConnID>    >` under `Into< Option<ServiceID> >`,
/// not under `&WeakAddr<Self>`).
fn align_runs(seqs: &[&[Node]], kind: Kind) -> (Vec<String>, bool) {
    let mut out = Vec::with_capacity(seqs.len());
    let mut padded = false;
    let mut start = 0;
    while start < seqs.len() {
        // Lone atoms, the same method or field on different receivers, line up their `.`
        // (decided): `request_handle.await );` / `other_handle  .await );`.
        let lone = |s: &[Node]| match s {
            [Node::Atom(a)] => Some(a.trim().to_owned()),
            _ => None,
        };
        let mut end = start;
        while end < seqs.len() && lone(seqs[end]).is_some() {
            end += 1;
        }
        let atoms: Vec<String> = seqs[start..end].iter().filter_map(|s| lone(s)).collect();
        let nested = DEPTH.with(|d| d.get()) > 0;
        if nested
            && atoms.len() >= 2
            && atoms.windows(2).any(|w| w[0] != w[1])
            && same_method(&atoms)
        {
            let w = atoms.iter().map(|a| width(a)).max().unwrap_or(0);
            for a in &atoms {
                let dot = a.rfind('.').unwrap();
                padded |= width(a) < w;
                out.push(format!(
                    "{}{}{}",
                    &a[..dot],
                    " ".repeat(w - width(a)),
                    &a[dot..]
                ));
            }
            start = end;
            continue;
        }
        let key = shape_key(seqs[start]);
        let mut end = start + 1;
        while end < seqs.len()
            && key.is_some()
            && shape_key(seqs[end]) == key
            && same_counts_or_callee(seqs[start], seqs[end])
            && (BRANCHES.with(|b| b.get())
                || crate::align_cost::COLUMN.accepts(crate::align_cost::Cost::spaces(max_move(
                    &seqs[start..=end],
                    kind,
                ))))
        {
            end += 1;
        }
        if end - start >= 2 {
            let (parts, p) = align_seqs(&seqs[start..end], kind);
            padded |= p;
            out.extend(parts);
        } else {
            out.push(render_plain(seqs[start]));
        }
        start = end;
    }
    (out, padded)
}

/// Whether the argument lists of `a` and `b` can share columns: as many arguments, or a call of the
/// same function or macro (decided). `.env( "PATH", PATH )` is not aligned with `.stdin( input )`,
/// but `write!( f, "{} ({})"    , … )` is with `write!( f, "{} ({}, {})", …, … )`. Only argument
/// lists: struct literals `Sum   { total: 5, inner }` / `SumIn { count: 0     }` and slice patterns
/// `[ "core"  , "bare"            ]` / `[ "remote", "gitolite", "url" ]` keep their columns.
fn same_counts_or_callee(a: &[Node], b: &[Node]) -> bool {
    a.iter().zip(b).enumerate().all(|(k, pair)| match pair {
        (
            Node::Group {
                open: '(',
                items: ia,
                ..
            },
            Node::Group { items: ib, .. },
        ) if ia.len() != ib.len() => {
            let callee = |s: &[Node]| match k.checked_sub(1).map(|p| &s[p]) {
                Some(Node::Atom(t)) => t.trim().trim_start_matches('!').to_owned(),
                _ => String::new(),
            };
            !callee(a).is_empty() && callee(a) == callee(b)
        }
        _ => true,
    })
}

/// The form of a leading atom: its names replaced by `_`, keywords and symbols kept. Names may
/// differ between aligned lines (`impl BoundsIn` / `impl BoundsOut`), the form may not (`Addr`
/// is not aligned with `impl BoundsIn`).
fn atom_form(atom: &str) -> String {
    const KEYWORDS: &[&str] = &["impl", "dyn", "mut", "ref", "const", "unsafe", "fn", "as"];
    let mut out = String::new();
    let mut word = String::new();
    // A leading `!` has a column of its own, so it does not change the form: `!text.contains` is
    // aligned with `text.contains`.
    let atom = atom.trim().trim_start_matches('!');
    for c in atom.chars().chain([' ']) {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            let keyword = KEYWORDS.contains(&word.as_str());
            out.push_str(if keyword { &word } else { "_" });
            word.clear();
        }
        out.push(c);
    }
    out.trim_end().to_owned()
}

/// The most spaces alignment inserts in one place, in any of `seqs`: the longest run of spaces in
/// an aligned line, less the one space that was there.
fn max_move(seqs: &[&[Node]], kind: Kind) -> usize {
    let (aligned, _) = align_seqs(seqs, kind);
    // Every line a call of the same function or method: worth more spaces before its end.
    let calls: Option<Vec<(String, usize)>> = seqs.iter().map(|s| call_of(s)).collect();
    let same_call = calls.is_some_and(|c| {
        let names: Vec<&str> = c.iter().map(|(n, _)| n.as_str()).collect();
        c.windows(2).all(|w| w[0].1 == w[1].1)
            && (names.windows(2).all(|w| w[0] == w[1]) || same_method(&names))
    });
    let longest_run = |s: &str| {
        s.split(|c| c != ' ')
            .map(str::len)
            .max()
            .unwrap_or(0)
            .saturating_sub(1)
    };
    aligned
        .iter()
        .map(|a| {
            // Spaces before the closing delimiters that end the line are a terminator's, like
            // the space before a comma: they have their own limit, `COLUMN_TERMINATOR`. Not the `>`
            // of a generic: padding inside `< Wf >` is in the middle of a type (decided).
            let a = a.trim_end();
            let tail = a.len() - a.trim_end_matches([')', ']', '}', ';', ',', ' ']).len();
            let (body, end) = a.split_at(a.len() - tail);
            let term = crate::align_cost::Cost::spaces(longest_run(end)).same_form(same_call);
            if !crate::align_cost::COLUMN_TERMINATOR.accepts(term) {
                usize::MAX
            } else {
                longest_run(body)
            }
        })
        .max()
        .unwrap_or(0)
}

/// The structure of a sequence up to its last group: the text of each atom but the first (a
/// variant, method or type name may differ: `Runtime( … )`, `Handle ( … )`, `Vec   < … >`) and
/// the opening delimiter of each group. `None` without a group.
fn shape_key(seq: &[Node]) -> Option<Vec<String>> {
    let last = seq.iter().rposition(|n| matches!(n, Node::Group { .. }))?;
    Some(
        seq[..=last]
            .iter()
            .enumerate()
            .map(|(k, n)| match n {
                // In patterns, any variant name: `#[ cfg( … ) ] InnerBh::AsyncStd( handle )`.
                Node::Atom(a) if k == 0 || names_free() => atom_form(a),
                // An operator split off the leading atom: names may differ there too.
                Node::Atom(a)
                    if starts_with_op(a) && seq[..k].iter().all(|n| matches!(n, Node::Atom(_))) =>
                {
                    atom_form(a)
                }
                Node::Atom(a) => a.trim().to_owned(),
                // An empty group cannot be aligned: `.unwrap()` ends a run of `.body( … )`.
                Node::Group { open, items, .. } if items.is_empty() => format!("{open}empty"),
                Node::Group { open, .. } => open.to_string(),
            })
            .collect(),
    )
}

/// Aligns sequences of nodes column by column. Returns the rendered sequences and whether any
/// padding was added.
/// Whether the arguments of two generics can be aligned: as many on both, and so for the generics
/// at the same place in them, at any depth (decided): `NurseryStream< Result< Response<Wf>,
/// PeerErr > >` does not align with `Addr< Peer<Wf> >`, but `Option< Arc<Semaphore> >` does with
/// `Option< Duration >`.
fn generics_alike(a: &[Vec<Node>], b: &[Vec<Node>]) -> bool {
    fn generics(item: &[Node]) -> Vec<&[Vec<Node>]> {
        item.iter()
            .filter_map(|n| match n {
                Node::Group {
                    open: '<', items, ..
                } => Some(items.as_slice()),
                _ => None,
            })
            .collect()
    }
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            generics(x)
                .iter()
                .zip(generics(y))
                .all(|(gx, gy)| generics_alike(gx, gy))
        })
}

fn align_seqs(seqs: &[&[Node]], kind: Kind) -> (Vec<String>, bool) {
    let mut out: Vec<String> = vec![String::new(); seqs.len()];
    let mut padded = false;
    // Whether the nodes at `j` can be aligned: same kind on every line, and outside declarations
    // the same call before a delimiter.
    let alignable = |j: usize| {
        seqs.iter().all(|s| j < s.len())
            && seqs.windows(2).all(|w| match (&w[0][j], &w[1][j]) {
                // In patterns, tight groups with the same contents line up their `(`: `Ok (_) =>`
                // / `Err(_) =>` (decided).
                (ga @ Node::Group { open: a, .. }, gb @ Node::Group { open: b, .. })
                    if PATTERNS.with(|p| p.get())
                        && a == b
                        && render_node(ga) == render_node(gb)
                        && !render_node(ga).starts_with(&format!("{a} ")) =>
                {
                    true
                }
                (Node::Atom(_), Node::Atom(_)) => true,
                (
                    Node::Group {
                        open: a,
                        items: ia,
                        spaced: sa,
                        ..
                    },
                    Node::Group {
                        open: b,
                        items: ib,
                        spaced: sb,
                        ..
                    },
                ) => {
                    // In patterns, a tight group of one item stays tight: `Ok(sum) =>` /
                    // `Err(e)  =>`. A tight tuple aligns its items: `(&Method::GET, "/"   )`.
                    // When one of them is spaced, all are, and they align (decided):
                    // `Ok ( handle ) =>` / `Err( err    ) =>`.
                    let tight = PATTERNS.with(|p| p.get())
                        && !(*sa || *sb)
                        && (ia.len() < 2 || ib.len() < 2);
                    a == b
                        && !ia.is_empty()
                        && !ib.is_empty()
                        && !tight
                        && (*a != '<' || generics_alike(ia, ib))
                }
                _ => false,
            })
            && (kind == Kind::Decl
                || (same_callee(seqs, j) && (j == 0 || same_callee(seqs, j - 1))))
    };
    let mut i = 0;
    loop {
        if !alignable(i) {
            break;
        }
        let parts: Vec<String> = match &seqs[0][i] {
            Node::Atom(_) => seqs.iter().map(|s| render_node(&s[i])).collect(),
            Node::Group { .. } => {
                let groups: Vec<&Node> = seqs.iter().map(|s| &s[i]).collect();
                let (parts, p) = align_group_nodes(&groups, kind);
                padded |= p;
                parts
            }
        };
        // Padded only when what follows is aligned too.
        let next = alignable(i + 1);
        // A leading `!` gets a column of its own afterwards: it does not count here.
        let bang = |p: &str| p.len() - p.trim_start_matches('!').len();
        let w = parts.iter().map(|p| width(p) - bang(p)).max().unwrap_or(0);
        // The same method on different receivers: the spaces go before the `.`.
        let last_word = |p: &str| p.trim_end().rsplit(' ').next().unwrap_or("").to_owned();
        let words: Vec<String> = parts.iter().map(|p| last_word(p)).collect();
        // Also when what follows is the same on every line, or nothing: the caller pads after it
        // to line up what closes the lines, and the spaces go before the `.` instead (decided):
        // `request_handle.x() );` / `other_handle  .x() );`.
        // Only inside a group: at the top of a line nothing after it is aligned.
        let nested = DEPTH.with(|d| d.get()) > 0;
        let last = nested
            && seqs
                .iter()
                .all(|s| render_plain(&s[i + 1..]) == render_plain(&seqs[0][i + 1..]));
        // The same function on different types, on similar lines: the spaces go before the `::`.
        let same_fn = || {
            let fname = |w: &str| {
                w.rsplit_once("::")
                    .map(|(t, f)| (t.to_owned(), f.to_owned()))
            };
            let names: Option<Vec<(String, String)>> = words.iter().map(|w| fname(w)).collect();
            names.is_some_and(|n| {
                n.windows(2).all(|w| w[0].1 == w[1].1)
                    && n.iter()
                        .all(|(t, _)| t.chars().all(|c| c.is_alphanumeric() || c == '_'))
            }) && same_structure(seqs, i, &words)
        };
        let before_dot = matches!(seqs[0][i], Node::Atom(_))
            && (next || last)
            && words.windows(2).any(|w| w[0] != w[1])
            && (same_method(&words) || same_fn());
        for (k, part) in parts.iter().enumerate() {
            if before_dot && part == part.trim_end() {
                let missing = w + bang(part) - width(part);
                padded |= missing > 0;
                let dot = method_sep(part).unwrap();
                out[k].push_str(&format!(
                    "{}{}{}",
                    &part[..dot],
                    " ".repeat(missing),
                    &part[dot..]
                ));
            } else if next {
                padded |= width(part) - bang(part) < w;
                out[k].push_str(&pad(part, w + bang(part)));
            } else {
                out[k].push_str(part);
            }
        }
        i += 1;
        if !next {
            break;
        }
    }
    // The rest is not aligned.
    for (k, s) in seqs.iter().enumerate() {
        if i < s.len() {
            out[k].push_str(&render_plain(&s[i..]));
        }
    }
    (out, padded)
}

/// Aligns groups with the same opening delimiter: their items column by column, and their closing
/// delimiters.
fn align_group_nodes(groups: &[&Node], kind: Kind) -> (Vec<String>, bool) {
    // Variant calls of different names align only at the top of an arm body, not nested:
    // `Poll::Ready( Ok(()) )` / `Poll::Ready( Err(e) )`.
    let was_arms = ARM_BODIES.with(|b| b.replace(false));
    let result = align_group_nodes_inner(groups, kind);
    ARM_BODIES.with(|b| b.set(was_arms));
    result
}

fn align_group_nodes_inner(groups: &[&Node], kind: Kind) -> (Vec<String>, bool) {
    let mut lists = Vec::new();
    let mut any_spaced = false;
    let (mut open, mut close) = ('(', ')');
    for g in groups {
        if let Node::Group {
            open: o,
            close: c,
            spaced,
            items,
        } = g
        {
            lists.push(items);
            any_spaced |= *spaced;
            open = *o;
            close = *c;
        }
    }
    // An empty group has nothing to align (`alignable` keeps them out).
    if lists.iter().any(|l| l.is_empty()) {
        let plain = groups.iter().map(|g| render_node(g)).collect();
        return (plain, false);
    }
    // A `;` that ends every group is aligned like a comma: `{ type Return = Result<…> ; }` /
    // `{ type Return = ()          ; }`.
    let ends_semi = |l: &Vec<Vec<Node>>| {
        l.last().and_then(|item| item.last()).map_or(
            false,
            |n| matches!(n, Node::Atom(a) if a.trim_end().ends_with(';')),
        )
    };
    let semi = lists.iter().all(|l| ends_semi(l));
    let stripped: Vec<Vec<Vec<Node>>>;
    let lists: Vec<&Vec<Vec<Node>>> = if semi {
        stripped = lists
            .iter()
            .map(|l| {
                let mut l = (*l).clone();
                let last = l.last_mut().expect("not empty");
                if let Some(Node::Atom(a)) = last.pop() {
                    let rest = a.trim_end().trim_end_matches(';').trim_end();
                    if !rest.is_empty() {
                        last.push(Node::Atom(rest.to_owned()));
                    }
                }
                l
            })
            .collect();
        stripped.iter().collect()
    } else {
        lists
    };
    if lists
        .iter()
        .any(|l| l.last().map_or(true, |i| i.is_empty()))
    {
        let plain = groups.iter().map(|g| render_node(g)).collect();
        return (plain, false);
    }
    let mut contents: Vec<Vec<String>> = vec![Vec::new(); lists.len()];
    let mut padded = false;
    let mut k = 0;
    loop {
        if !lists.iter().all(|l| k < l.len()) {
            break;
        }
        let items: Vec<&[Node]> = lists.iter().map(|l| l[k].as_slice()).collect();
        // Runs of items with the same structure are aligned on their own, like lines.
        DEPTH.with(|d| d.set(d.get() + 1));
        let (parts, p) = align_runs(&items, kind);
        DEPTH.with(|d| d.set(d.get() - 1));
        padded |= p;
        // Leading `&`, `*` and `!` are right-aligned, so what follows lines up: `( &Method::GET`
        // / `(  Method::GET`, `( !text.contains(` / `(  text.contains(` (decided).
        let sigils = |s: &str| s.len() - s.trim_start_matches(['&', '*', '!']).len();
        let most = parts.iter().map(|p| sigils(p)).max().unwrap_or(0);
        let parts: Vec<String> = if most > 0 && parts.iter().any(|p| sigils(p) < most) {
            padded = true;
            parts
                .into_iter()
                .map(|p| format!("{}{p}", " ".repeat(most - sigils(&p))))
                .collect()
        } else {
            parts
        };
        let w = parts.iter().map(|p| width(p)).max().unwrap_or(0);
        for (n, part) in parts.into_iter().enumerate() {
            // Padded so the next item starts in the same column.
            if k + 1 < lists[n].len() {
                padded |= width(&part) < w;
                contents[n].push(pad(&part, w));
            } else {
                contents[n].push(part);
            }
        }
        k += 1;
    }
    for (n, l) in lists.iter().enumerate() {
        for item in &l[k.min(l.len())..] {
            contents[n].push(render_plain(item));
        }
    }
    let mut joined: Vec<String> = contents.iter().map(|c| c.join(", ")).collect();
    if semi {
        let w = joined.iter().map(|j| width(j)).max().unwrap_or(0);
        let ragged = joined.iter().any(|j| width(j) < w);
        padded |= ragged;
        joined = joined
            .iter()
            .map(|j| {
                if ragged {
                    format!("{} ;", pad(j, w))
                } else {
                    format!("{j};")
                }
            })
            .collect();
    }
    let w = joined.iter().map(|j| width(j)).max().unwrap_or(0);
    padded |= joined.iter().any(|j| width(j) < w);
    // A generic that only wraps another one whose brackets are spaced stays tight, like nested
    // parentheses: `Into<Option< ServiceID >>`, never `> >` (decided, `err_ctx`).
    let wraps_spaced = open == '<'
        && joined.iter().all(|j| {
            let (name, inner) = j.split_once('<').unwrap_or((j, ""));
            !j.contains(", ")
                && !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == ':')
                && inner.starts_with(' ')
                && j.trim_end().ends_with(" >")
                && !j.trim_end().ends_with("> >")
        });
    // A nested call stays tight when it is padded, so the nesting shows (decided):
    // `plan(w1            , w2)` / `plan(Oid::ZERO_SHA1, w1)`. Not in patterns and like items.
    let nested_call =
        open == '(' && DEPTH.with(|d| d.get()) > 0 && kind != Kind::Decl && !names_free();
    let spaced = if nested_call {
        any_spaced
    } else {
        (any_spaced || padded) && !wraps_spaced
    };
    let out = joined
        .iter()
        .map(|j| {
            let sp = if spaced { " " } else { "" };
            format!("{open}{sp}{}{sp}{close}", pad(j, w))
        })
        .collect();
    (out, padded)
}

/// The `.` of each method call in the chain that ends `b`, last first, after a receiver: for
/// `pid.parse().ok()?`, the `.` of `.ok()?` then that of `.parse().ok()?`. A `?` or `.await`
/// belongs to the call before it.
pub(crate) fn call_dots(b: &str) -> Vec<usize> {
    let mut out = Vec::new();
    let mut t = b.trim_end();
    loop {
        let u = t.trim_end_matches('?');
        let u = u.strip_suffix(".await").unwrap_or(u);
        if !u.ends_with(')') {
            break;
        }
        let Some(open) = (0..u.len())
            .rev()
            .find(|&i| matching(u, i) == Some(u.len() - 1))
        else {
            break;
        };
        let name = &u[..open];
        let Some(dot) = name.rfind('.') else { break };
        let ident = &name[dot + 1..];
        let simple = !ident.is_empty() && ident.chars().all(|c| c.is_alphanumeric() || c == '_');
        if !simple || u[..dot].trim().is_empty() || u[..dot].ends_with(['.', ' ']) {
            break;
        }
        out.push(dot);
        t = &u[..dot];
    }
    out
}

/// The `.` of the method call that ends `b`, `addr.id().into()`, after a receiver.
pub(crate) fn last_call(b: &str) -> Option<usize> {
    call_dots(b).first().copied()
}

/// When every body ends with the same method calls, `.into()` or `.parse().ok()?`, those calls in
/// a column of their own after the receivers (decided, `err_ctx`): `addr.id()   .into()` /
/// `addr.name() .into()`. All the calls they have in common line up, not only the last one.
pub(crate) fn common_call(bodies: &[String]) -> Option<Vec<String>> {
    if bodies.len() < 2 {
        return None;
    }
    let dots: Vec<Vec<usize>> = bodies.iter().map(|b| call_dots(b)).collect();
    // The longest chain of calls all bodies end with.
    let common = |k: usize| {
        let first = bodies[0][*dots[0].get(k)?..].trim_end();
        bodies
            .iter()
            .zip(&dots)
            .all(|(b, d)| d.get(k).is_some_and(|&d| b[d..].trim_end() == first))
            .then_some(())
    };
    let n = (0..).take_while(|&k| common(k).is_some()).count();
    if n == 0 {
        return None;
    }
    let dots: Vec<usize> = dots.iter().map(|d| d[n - 1]).collect();
    let call = bodies[0][dots[0]..].trim_end();
    let widths: Vec<usize> = bodies
        .iter()
        .zip(&dots)
        .map(|(b, &d)| width(&b[..d]))
        .collect();
    let (lo, hi) = (*widths.iter().min()?, *widths.iter().max()?);
    if lo == hi || !crate::align_cost::COMMON_CALL.accepts(crate::align_cost::Cost::of([lo, hi])) {
        return None;
    }
    Some(
        bodies
            .iter()
            .zip(&dots)
            .map(|(b, &d)| format!("{} {}", pad(&b[..d], hi), call))
            .collect(),
    )
}

/// The aligned lines of a group, or `None` to leave it as it is.
fn render_group(
    group: &[&Parsed],
    kind: Kind,
    prefixes: &[&str],
    padded_before: bool,
    tab: usize,
) -> Option<Vec<String>> {
    let term = group[0].term;
    if group.iter().any(|p| p.term != term) {
        return None;
    }
    let seqs: Vec<&[Node]> = group.iter().map(|p| p.nodes.as_slice()).collect();
    let (bodies, padded) = align_runs(&seqs, kind);
    // A leading `&` or `*` of declarations has its own column, so what follows lines up:
    // `addr: &WeakAddr<Self>` / `sid :  impl Into<…>` (decided, `err_ctx`).
    // Three columns: the `&`, its lifetime or `mut`, then the type, each lined up at its start
    // (decided): `&    str` / `&mut Vec<u8>` / `     usize` / `&'a  [u8]`.
    let prefix = |s: &str| -> (usize, usize) {
        let s = s.trim_start();
        let after_sigil = s.trim_start_matches(['&', '*']);
        let sigil = s.len() - after_sigil.len();
        let mut rest = after_sigil;
        if sigil > 0 {
            if let Some(after) = rest.strip_prefix('\'') {
                let end = after
                    .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .unwrap_or(after.len());
                if after[end..].starts_with(' ') {
                    rest = after[end..].trim_start();
                }
            }
            rest = rest.strip_prefix("mut ").unwrap_or(rest);
        }
        (sigil, after_sigil.len() - rest.len())
    };
    let parts: Vec<(usize, usize)> = bodies.iter().map(|b| prefix(b)).collect();
    let (w1, w2) = parts
        .iter()
        .fold((0, 0), |(a, b), &(s, m)| (a.max(s), b.max(m)));
    let ragged = w1 > 0 && parts.iter().any(|&p| p != (w1, w2));
    let (bodies, padded) = if kind == Kind::Decl && ragged {
        // The space before the bodies is the smallest of the group, so extra spaces in the source
        // do not add up.
        let lead = |b: &str| b.len() - b.trim_start().len();
        let base = bodies.iter().map(|b| lead(b)).min().unwrap_or(0);
        let bodies = bodies
            .iter()
            .zip(&parts)
            .map(|(b, &(s, m))| {
                let t = b.trim_start();
                // The lifetime keeps one space before the type: `'a ` is padded as `'a  `.
                let mid = t[s..s + m].trim_end();
                let mid = if m == 0 {
                    String::new()
                } else {
                    format!("{mid} ")
                };
                format!(
                    "{}{}{}{}",
                    " ".repeat(base),
                    pad(&t[..s], w1),
                    pad(&mid, w2),
                    &t[s + m..]
                )
            })
            .collect();
        (bodies, true)
    } else {
        (bodies, padded)
    };
    // Nothing to align: leave the lines as they are.
    if kind == Kind::Other && !padded {
        let plain: Vec<String> = seqs.iter().map(|s| render_plain(s)).collect();
        let unchanged = plain
            .iter()
            .zip(&bodies)
            .all(|(p, b)| p.trim_end() == b.trim_end());
        if unchanged {
            return None;
        }
    }
    let bodies: Vec<String> = bodies.iter().map(|b| b.trim_end().to_owned()).collect();
    let w = bodies.iter().map(|b| width(b)).max().unwrap_or(0);
    let widths_differ = bodies.iter().any(|b| width(b) < w);
    // The terminators are aligned in parts, so none gets more than `align_cost::ARM_BODIES` spaces.
    // A comma aligned with no other line has no space before it.
    let body_widths: Vec<usize> = bodies.iter().map(|b| width(b)).collect();
    let mut term_col = vec![0; bodies.len()];
    let mut alone = vec![false; bodies.len()];
    for (start, end) in crate::align::spread_parts(&body_widths, crate::align_cost::ARM_BODIES) {
        let col = body_widths[start..end].iter().max().copied().unwrap_or(0);
        term_col[start..end].fill(col);
        alone[start] = end - start == 1;
    }
    let lines: Vec<String> = bodies
        .iter()
        .zip(prefixes)
        .zip(term_col.iter().zip(&alone))
        .map(|((b, indent), (&w, &alone))| match term {
            Some(',') if alone => format!("{indent}{b},"),
            None => format!("{indent}{b}"),
            // After aligned code, `;` is aligned too: `… } ;`.
            Some(';') if kind == Kind::Other && (!padded || alone || indent.trim().is_empty()) => {
                format!("{indent}{b};")
            }
            Some(t) => {
                let space = match t {
                    ',' => padded || padded_before || widths_differ,
                    // Spaced after an assignment, `let sum = Sum { … } ;`, not after a call
                    // statement, `col.insert( … );`.
                    ';' if kind == Kind::Other => !indent.trim().is_empty(),
                    _ => widths_differ,
                };
                let sp = if space { " " } else { "" };
                format!("{indent}{}{sp}{t}", pad(b, w))
            }
        })
        .collect();
    let too_wide = lines
        .iter()
        .any(|l| display_width(l, tab) > MAX_ALIGNED_WIDTH);
    (!too_wide).then_some(lines)
}

/// Outside declarations, an atom followed by a delimiter is aligned only when it ends with the same
/// call on every line (`col.insert(`, `write!(`), or when the lines are a method chain
/// (`.status(` and `.body  (`).
fn same_callee(seqs: &[&[Node]], i: usize) -> bool {
    let followed_by_group = seqs
        .iter()
        .all(|s| matches!(s.get(i + 1), Some(Node::Group { .. })));
    if !followed_by_group || names_free() {
        return true;
    }
    // Struct literals may differ in name: `Sum   { total: 5 }` / `SumIn { count: 0 }`.
    let struct_lits = seqs
        .iter()
        .all(|s| matches!(s.get(i + 1), Some(Node::Group { open: '{', .. })));
    if struct_lits {
        return true;
    }
    let atoms: Vec<&str> = seqs
        .iter()
        .map(|s| match &s[i] {
            Node::Atom(a) => a.trim(),
            _ => "",
        })
        .collect();
    if i == 0 && atoms.iter().all(|a| a.starts_with('.')) {
        return true;
    }
    // A leading `!` has a column of its own: `!text.contains` calls `text.contains`.
    let callee = |a: &str| {
        a.rsplit(' ')
            .next()
            .unwrap_or("")
            .trim_start_matches('!')
            .to_owned()
    };
    // In arm bodies, a call of a variant on every line, whatever its name (decided):
    // `Ok ( Response::Nothing            )` / `Err( PeerErr::HandlerDead { ctx } )`.
    let variant = |a: &str| {
        a.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            && a.chars().all(|c| c.is_alphanumeric() || c == '_')
    };
    // The call is the whole body: not `Ok(()).into()`.
    let whole = seqs.iter().all(|s| s.len() == i + 2);
    if i == 0 && whole && ARM_BODIES.with(|b| b.get()) && atoms.iter().all(|a| variant(a)) {
        return true;
    }
    atoms.windows(2).all(|w| callee(w[0]) == callee(w[1]))
        || same_method(&atoms.iter().map(|a| callee(a)).collect::<Vec<_>>())
        || same_structure(
            seqs,
            i,
            &atoms.iter().map(|a| callee(a)).collect::<Vec<_>>(),
        )
}

/// Calls of different functions with the same structure: as many arguments, on lines that are
/// similar (`MIN_SIMILARITY`). Only the names differ, so everything else lines up (decided):
/// `move |e| connect_submit( e, addr1.clone() );` / `move |e| connect_reset ( e, addr2.clone() );`.
/// `Spawner::Runtime( … )` and `Some( … )` are not similar.
fn same_structure(seqs: &[&[Node]], i: usize, callees: &[String]) -> bool {
    let name = |c: &str| {
        !c.is_empty()
            && c.chars()
                .all(|ch| ch.is_alphanumeric() || ch == '_' || ch == ':')
    };
    let counts: Vec<usize> = seqs
        .iter()
        .filter_map(|s| match s.get(i + 1) {
            Some(Node::Group {
                open: '(', items, ..
            }) => Some(items.len()),
            _ => None,
        })
        .collect();
    // Only the name differs: the same path, one segment apart (`warp::fs::dir` / `warp::fs::file`,
    // not `Spawner::Runtime` / `Rc::new`).
    let one_apart = |a: &str, b: &str| {
        let (sa, sb): (Vec<&str>, Vec<&str>) = (a.split("::").collect(), b.split("::").collect());
        sa.len() == sb.len() && sa.iter().zip(&sb).filter(|(x, y)| x != y).count() <= 1
    };
    counts.len() == seqs.len()
        && counts.windows(2).all(|w| w[0] == w[1])
        && callees.iter().all(|c| name(c))
        && callees.windows(2).all(|w| one_apart(&w[0], &w[1]))
        && seqs
            .windows(2)
            .all(|w| similar(&render_plain(w[0]), &render_plain(w[1])))
}

/// A line that is one call: its callee and its number of arguments.
fn call_of(nodes: &[Node]) -> Option<(String, usize)> {
    match nodes {
        [
            Node::Atom(a),
            Node::Group {
                open: '(', items, ..
            },
        ] => Some((a.trim().to_owned(), items.len())),
        _ => None,
    }
}

/// Where the method or function starts in a callee: after its last `.`, or after its last `::`,
/// the same function on different types (decided): `AsyncStd   ::block_on(` /
/// `AsyncGlobal::block_on(`.
fn method_sep(c: &str) -> Option<usize> {
    match (c.rfind('.'), c.rfind("::")) {
        (Some(d), Some(p)) => Some(d.max(p)),
        (d, p) => d.or(p),
    }
}

/// The calls of the same method on different receivers: `installed.push(` / `upgraded.push(`
/// (decided). Their receivers are padded so the `.` lines up: `upgraded .push(`.
fn same_method<S: AsRef<str>>(callees: &[S]) -> bool {
    let method = |c: &str| {
        let (recv, m) = c.rsplit_once('.')?;
        let simple = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_');
        (simple(recv.trim_start_matches(['&', '*', '!'])) && simple(m)).then(|| m.to_owned())
    };
    let first = callees.first().and_then(|c| method(c.as_ref()));
    if first.is_none() || !callees.iter().all(|c| method(c.as_ref()) == first) {
        return false;
    }
    let receivers = callees.iter().map(|c| width(c.as_ref()));
    crate::align_cost::RECEIVERS.accepts(crate::align_cost::Cost::of(receivers))
}

/// Whether two lines share at least `MIN_SIMILARITY` of their tokens, in order.
fn similar(a: &str, b: &str) -> bool {
    let ta = tokens(a);
    let tb = tokens(b);
    if ta.is_empty() || tb.is_empty() {
        return false;
    }
    let lcs = lcs(&ta, &tb);
    2.0 * lcs as f64 / (ta.len() + tb.len()) as f64 >= MIN_SIMILARITY
}

fn tokens(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let start = i;
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        } else if c == b'"' {
            i = skip_string(s, i).unwrap_or(b.len());
        } else if s[i..].starts_with("/*") {
            i = skip_comment(s, i).unwrap_or(b.len());
        } else if c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80 {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] >= 0x80) {
                i += 1;
            }
        } else if s[i..].starts_with("::") || s[i..].starts_with("=>") || s[i..].starts_with("->") {
            i += 2;
        } else {
            i += 1;
        }
        // Do not split a multi-byte character.
        while !s.is_char_boundary(i) {
            i += 1;
        }
        out.push(&s[start..i]);
    }
    out
}

fn lcs(a: &[&str], b: &[&str]) -> usize {
    let mut prev = vec![0usize; b.len() + 1];
    for x in a {
        let mut cur = vec![0usize; b.len() + 1];
        for (j, y) in b.iter().enumerate() {
            cur[j + 1] = if x == y {
                prev[j] + 1
            } else {
                prev[j + 1].max(cur[j])
            };
        }
        prev = cur;
    }
    prev[b.len()]
}
