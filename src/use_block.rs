//! Structural formatting (fork only): `use_aligned_block`.
//!
//! A `use` that fits on one line is written there (form A, STYLE.md §9). Otherwise, and always
//! when it has several roots, it becomes a block in aligned columns (form C):
//!
//! ```text
//! use
//! {
//! 	thespis           :: { *                                       } ,
//! 	futures::executor :: { block_on                                } ,
//! 	std               :: { error::Error, num::NonZeroUsize, thread } ,
//! };
//! ```
//!
//! Each entry is a row: its path up to the last `::`, then what follows, then `,`; the three are
//! aligned in columns. A list too long for the line width is split evenly by repeating the root.
//! A root that would need `NEST_MIN_ROWS` rows or more (2 for a path of several segments or a list
//! with renames) becomes a nested block (`futures::` and `{` on the next line), with the same rules
//! inside, and `as` aligned. Blank lines between entries
//! are kept and end an alignment group. So do `//` comments on their own lines between the entries
//! of `use { … }` or before the first, which stay above the entry that follows them. A `use` with
//! other comments inside is left to the stock layout.

use crate::config::Config;
use crate::imports::{UseSegmentKind, UseTree};
use crate::rewrite::RewriteContext;
use crate::shape::{Indent, Shape};
use crate::utils::mk_sp;

/// A root that needs this many rows or more is written as a nested block…
const NEST_MIN_ROWS: usize = 3;
/// …and with this many if its path has several segments or its list has `as` renames: repeating
/// a long root is noisy, and renames read better in a column.
const NEST_MIN_ROWS_LONG: usize = 2;

/// The `use` item as form A or C, without attributes. `None` for the stock layout.
pub(crate) fn rewrite_use(
    context: &RewriteContext<'_>,
    tree: &UseTree,
    vis: &str,
    shape: Shape,
) -> Option<String> {
    if !context.config.use_aligned_block() {
        return None;
    }
    // Equal trees are laid out alike, whatever way they were written (decided):
    // `channel::mpsc::Receiver, channel::mpsc::UnboundedReceiver` is
    // `channel::mpsc::{ Receiver, UnboundedReceiver }`.
    let mut merged = tree.clone();
    if let Some(UseSegmentKind::List(items)) = merged.path.last_mut().map(|s| &mut s.kind) {
        merge_items(items, context.config);
    }
    let tree = &merged;
    let unwrapped = if tree.path.len() == 1 {
        // `use { … }`: the entries are a list.
        let mut tree = tree.clone();
        if let Some(UseSegmentKind::List(items)) = tree.path.last_mut().map(|s| &mut s.kind) {
            unwrap_items(items, context.config);
        }
        tree
    } else {
        unwrap_single(tree, context.config)
    };
    let tree = &unwrapped;
    let snippet = context.snippet(tree.span);
    if snippet.contains("/*") {
        return None;
    }
    let comments = snippet.matches("//").count();
    let (last, prefix) = tree.path.split_last()?;
    let UseSegmentKind::List(entries) = &last.kind else {
        return None;
    };
    // Comments only between the entries of `use { … }`.
    if entries.is_empty() || comments > 0 && (!prefix.is_empty() || entries.len() < 2) {
        return None;
    }
    let config = context.config;
    let one_line_fits = |body: &str| {
        let line = format!("{vis}use {body};");
        shape.indent.width() + width(&line, config) <= config.max_width()
    };

    let entries: Vec<Entry> = if prefix.is_empty() {
        if let [entry] = entries.as_slice() {
            let body = render(entry, config);
            if one_line_fits(&body) {
                return Some(format!("{vis}use {body};"));
            }
        }
        entries.iter().map(|e| Entry::new(e)).collect()
    } else {
        // `use root::{ … }` that does not fit: one root, repeated as needed.
        let body = render(tree, config);
        if one_line_fits(&body) {
            return Some(format!("{vis}use {body};"));
        }
        vec![Entry {
            tree: tree.clone(),
            nestable: false,
            blank_before: false,
            comment: Vec::new(),
        }]
    };
    let mut entries = entries;
    mark_blank_lines(context, &mut entries);
    if comments > 0 {
        take_leading_comment(context, tree.span.lo(), &mut entries[0]);
        // `use { … }` only, and every comment must have been taken by `mark_blank_lines`: none
        // after an entry on its line, before the first one, or inside one.
        let taken: usize = entries.iter().map(|e| e.comment.len()).sum();
        if taken != comments {
            return None;
        }
    }

    let indent = shape.indent;
    let mut out = format!("{vis}use\n{}{{\n", indent.to_string(config));
    for line in block_lines(context, &entries, indent.block_indent(config)) {
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str(&indent.to_string(config));
    out.push_str("};");
    Some(out)
}

struct Entry {
    tree: UseTree,
    /// May become a nested block (not the single root of `use root::{ … }`).
    nestable: bool,
    /// A blank line before it, or before its comment, in the source.
    blank_before: bool,
    /// The `//` comment lines right above it, trimmed.
    comment: Vec<String>,
}

impl Entry {
    fn new(tree: &UseTree) -> Entry {
        Entry {
            tree: tree.clone(),
            nestable: true,
            blank_before: false,
            comment: Vec::new(),
        }
    }
}

/// Marks the entries that have a blank line before them in the source, and takes the comment
/// lines between an entry and the one before it. A gap with anything else keeps its comments
/// untaken, so the caller falls back to the stock layout.
fn mark_blank_lines(context: &RewriteContext<'_>, entries: &mut [Entry]) {
    for k in 1..entries.len() {
        let (lo, hi) = (entries[k - 1].tree.span.hi(), entries[k].tree.span.lo());
        if lo < hi {
            // Entries may have been sorted: only the text between neighbours in the source counts.
            let gap = context.snippet(mk_sp(lo, hi));
            // The first line ends the previous entry: a comment there is a trailing one.
            let mut lines = gap.split('\n');
            let first = lines.next().unwrap_or("");
            if !first.chars().all(|c| c.is_whitespace() || c == ',') {
                continue;
            }
            // Without the last line, the indentation of the entry.
            let mut lines: Vec<&str> = lines.map(str::trim).collect();
            lines.pop();
            if !lines.iter().all(|l| l.is_empty() || l.starts_with("//")) {
                continue;
            }
            let start = lines
                .iter()
                .position(|l| !l.is_empty())
                .unwrap_or(lines.len());
            entries[k].blank_before = start > 0;
            entries[k].comment = lines[start..]
                .iter()
                .filter(|l| !l.is_empty())
                .map(|l| l.to_string())
                .collect();
        }
    }
}

/// Takes the comment lines between the `{` of `use {` and the first entry (the span of the tree
/// starts at `use`).
fn take_leading_comment(context: &RewriteContext<'_>, lo: rustc_span::BytePos, first: &mut Entry) {
    let hi = first.tree.span.lo();
    if lo >= hi {
        return;
    }
    let gap = context.snippet(mk_sp(lo, hi));
    let Some((before, after)) = gap.split_once('{') else {
        return;
    };
    let mut lines: Vec<&str> = after.split('\n').map(str::trim).collect();
    // The first line ends at `{`, the last is the indentation of the entry.
    let (head, tail) = (lines.remove(0), lines.pop());
    let ok = before.trim_end().ends_with("use") && head.is_empty() && tail.is_some();
    if ok && lines.iter().all(|l| l.is_empty() || l.starts_with("//")) {
        first.comment = lines
            .into_iter()
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect();
    }
}

/// A row in columns: `path :: rest ,`.
struct Row {
    /// The path before the last `::`, empty for a single segment.
    path: String,
    /// A list (`{ items }`), or what follows the last `::`.
    rest: Rest,
}

enum Rest {
    List(Vec<String>),
    /// A name with an optional `as` alias, or a glob.
    Name(String, Option<String>),
}

/// The lines of the inside of a block, with `indent`. Blank lines end an alignment group.
fn block_lines(context: &RewriteContext<'_>, entries: &[Entry], indent: Indent) -> Vec<String> {
    let mut lines = Vec::new();
    let mut start = 0;
    let pad = indent.to_string(context.config).into_owned();
    for k in 1..=entries.len() {
        let ends = |e: &Entry| e.blank_before || !e.comment.is_empty();
        if k == entries.len() || ends(&entries[k]) {
            if start > 0 && entries[start].blank_before {
                lines.push(String::new());
            }
            for c in &entries[start].comment {
                lines.push(format!("{pad}{c}"));
            }
            lines.extend(segment_lines(context, &entries[start..k], indent));
            start = k;
        }
    }
    lines
}

/// The path of a `root::{ … }` entry, the key of its rows.
fn list_key(tree: &UseTree, config: &Config) -> Option<String> {
    let (last, prefix) = tree.path.split_last()?;
    match &last.kind {
        UseSegmentKind::List(_) if !prefix.is_empty() => Some(render_path(prefix, config)),
        _ => None,
    }
}

/// Removes the braces around a single item, `convert::{ TryFrom }` → `convert::TryFrom`, at every
/// level (not around `self`, `io::{ self }`). An item whose root another item of its list shares is
/// unwrapped only inside: its rows are merged again, and a split may leave a row with one item.
fn unwrap_single(tree: &UseTree, config: &Config) -> UseTree {
    let mut tree = tree.clone();
    if let Some(UseSegmentKind::List(items)) = tree.path.last_mut().map(|s| &mut s.kind) {
        unwrap_items(items, config);
    }
    unwrap_own(&mut tree);
    tree
}

/// Merges the items of a list that share the path before their last segment, at every level:
/// `task::Spawn, task::{ SpawnExt }` → `task::{ Spawn, SpawnExt }`.
fn merge_items(items: &mut Vec<UseTree>, config: &Config) {
    for item in items.iter_mut() {
        if let Some(UseSegmentKind::List(inner)) = item.path.last_mut().map(|s| &mut s.kind) {
            merge_items(inner, config);
        }
    }
    let prefix =
        |t: &UseTree| (t.path.len() >= 2).then(|| render_path(&t.path[..t.path.len() - 1], config));
    let mut out: Vec<UseTree> = Vec::with_capacity(items.len());
    let mut taken = vec![false; items.len()];
    for k in 0..items.len() {
        if taken[k] {
            continue;
        }
        let Some(key) = prefix(&items[k]) else {
            out.push(items[k].clone());
            continue;
        };
        let group: Vec<usize> = (k..items.len())
            .filter(|&j| !taken[j] && prefix(&items[j]).as_ref() == Some(&key))
            .collect();
        if group.len() < 2 {
            out.push(items[k].clone());
            continue;
        }
        let mut subs: Vec<UseTree> = Vec::new();
        for &j in &group {
            taken[j] = true;
            let member = &items[j];
            let last = member.path.last().expect("two segments").clone();
            match last.kind {
                UseSegmentKind::List(inner) => subs.extend(inner),
                kind => {
                    let mut sub = member.clone();
                    sub.path = vec![crate::imports::UseSegment {
                        kind,
                        style_edition: last.style_edition,
                    }];
                    subs.push(sub);
                }
            }
        }
        merge_items(&mut subs, config);
        let mut tree = items[k].clone();
        let style_edition = tree.path.last().expect("two segments").style_edition;
        tree.path.pop();
        tree.path.push(crate::imports::UseSegment {
            kind: UseSegmentKind::List(subs),
            style_edition,
        });
        out.push(tree);
    }
    *items = out;
}

/// `unwrap_single` for the items of a list.
fn unwrap_items(items: &mut [UseTree], config: &Config) {
    let keys: Vec<Option<String>> = items.iter().map(|i| list_key(i, config)).collect();
    for (n, item) in items.iter_mut().enumerate() {
        if let Some(UseSegmentKind::List(inner)) = item.path.last_mut().map(|s| &mut s.kind) {
            unwrap_items(inner, config);
        }
        let shared = keys[n].is_some() && keys.iter().filter(|k| **k == keys[n]).count() > 1;
        if !shared {
            unwrap_own(item);
        }
    }
}

/// Removes the braces of `tree` itself when they hold a single item.
fn unwrap_own(tree: &mut UseTree) {
    if tree.path.len() < 2 {
        return;
    }
    let Some(UseSegmentKind::List(items)) = tree.path.last().map(|s| &s.kind) else {
        return;
    };
    let inner = match items.as_slice() {
        [item]
            if !matches!(
                item.path.first().map(|s| &s.kind),
                Some(UseSegmentKind::Slf(_)) | None
            ) =>
        {
            item.path.clone()
        }
        _ => return,
    };
    tree.path.pop();
    tree.path.extend(inner);
}

/// Whether a use tree item is a direct rename, `Sender as FutSender` (not `error::Error as E`).
fn has_alias(tree: &UseTree) -> bool {
    tree.path.len() == 1
        && matches!(
            tree.path.last().map(|s| &s.kind),
            Some(
                UseSegmentKind::Ident(_, Some(_))
                    | UseSegmentKind::Slf(Some(_))
                    | UseSegmentKind::Super(Some(_))
                    | UseSegmentKind::Crate(Some(_))
            )
        )
}

/// The lines of a group of entries without blank lines between them.
fn segment_lines(context: &RewriteContext<'_>, entries: &[Entry], indent: Indent) -> Vec<String> {
    let config = context.config;
    let pad = indent.to_string(config).into_owned();
    let mut sorted: Vec<&Entry> = entries.iter().collect();
    sorted.sort_by_cached_key(|e| sort_key(&render(&e.tree, config)));
    let entries = sorted;
    // Rows per path when everything is flat.
    let flat: Vec<Row> = entries.iter().map(|e| row(&e.tree, config)).collect();
    let mut counts = std::collections::HashMap::<String, usize>::new();
    for (r, _) in split_rows(flat, indent, config) {
        *counts.entry(r.path).or_default() += 1;
    }
    // Whether a root has `as` renames in any of its entries.
    let mut renames = std::collections::HashSet::<String>::new();
    for e in &entries {
        if let (Some(key), Some(last)) = (list_key(&e.tree, config), e.tree.path.last()) {
            if let UseSegmentKind::List(items) = &last.kind {
                if items.iter().any(has_alias) {
                    renames.insert(key);
                }
            }
        }
    }
    let nest_key = |e: &Entry| {
        list_key(&e.tree, config).filter(|k| {
            let rows = counts.get(k).copied().unwrap_or(0);
            let long = k.contains("::") || renames.contains(k);
            e.nestable && (rows >= NEST_MIN_ROWS || (long && rows >= NEST_MIN_ROWS_LONG))
        })
    };

    // The flat rows first, then the nested blocks, each after a blank line.
    let (nested, flat): (Vec<&Entry>, Vec<&Entry>) =
        entries.iter().partition(|e| nest_key(e).is_some());
    let flat_rows = flat.iter().map(|e| row(&e.tree, config)).collect();
    let mut lines = group_lines(flat_rows, &pad, indent, config);
    let mut k = 0;
    while k < nested.len() {
        let key = nest_key(nested[k]).unwrap();
        // Entries with the same root go in one block.
        let mut inner_entries = Vec::new();
        while k < nested.len() && nest_key(nested[k]).as_ref() == Some(&key) {
            if let Some(UseSegmentKind::List(inner)) = nested[k].tree.path.last().map(|s| &s.kind) {
                inner_entries.extend(inner.iter().map(Entry::new));
            }
            k += 1;
        }
        mark_blank_lines(context, &mut inner_entries);
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!("{pad}{key}::"));
        lines.push(format!("{pad}{{"));
        lines.extend(block_lines(
            context,
            &inner_entries,
            indent.block_indent(config),
        ));
        lines.push(format!("{pad}}},"));
    }
    lines
}

fn row(tree: &UseTree, config: &Config) -> Row {
    let (last, prefix) = tree.path.split_last().unwrap();
    let path = render_path(prefix, config);
    let rest = match &last.kind {
        UseSegmentKind::List(items) => {
            let mut rendered: Vec<String> = items.iter().map(|i| render(i, config)).collect();
            sort_items(&mut rendered);
            Rest::List(rendered)
        }
        UseSegmentKind::Ident(name, alias) => Rest::Name(name.clone(), alias.clone()),
        UseSegmentKind::Slf(alias) => Rest::Name("self".to_owned(), alias.clone()),
        UseSegmentKind::Super(alias) => Rest::Name("super".to_owned(), alias.clone()),
        UseSegmentKind::Crate(alias) => Rest::Name("crate".to_owned(), alias.clone()),
        UseSegmentKind::Glob => Rest::Name("*".to_owned(), None),
    };
    Row { path, rest }
}

/// Aligns a group of rows: the `::`, the `}` of the lists, the `as` and the `,`.
fn group_lines(rows: Vec<Row>, pad: &str, indent: Indent, config: &Config) -> Vec<String> {
    if rows.is_empty() {
        return Vec::new();
    }
    let mut split = split_rows(rows, indent, config);
    // Among aligned rows with a list of several items, a single name keeps its braces, so the
    // lists line up (decided): `crate::iface :: { *  } ,` / `futures_task :: { FutureObj, … } ,`.
    // Only when all the aligned rows have one item do the braces go.
    let lists = split
        .iter()
        .any(|(r, a)| *a && matches!(&r.rest, Rest::List(items) if items.len() > 1));
    if lists {
        for (r, a) in split.iter_mut() {
            if let (true, false, Rest::Name(name, alias)) = (*a, r.path.is_empty(), &r.rest) {
                let item = match alias {
                    Some(alias) => format!("{name} as {alias}"),
                    None => name.clone(),
                };
                r.rest = Rest::List(vec![item]);
            }
        }
    }
    let path_col = split
        .iter()
        .filter(|(r, a)| *a && !r.path.is_empty())
        .map(|(r, _)| r.path.len())
        .max()
        .unwrap_or(0);

    let list_col = split
        .iter()
        .filter(|(_, a)| *a)
        .filter_map(|(r, _)| match &r.rest {
            Rest::List(items) => Some(items.join(", ").len()),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    let name_col = split
        .iter()
        .filter(|(_, a)| *a)
        .filter_map(|(r, _)| match &r.rest {
            Rest::Name(name, Some(_)) => Some(name.len()),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    let spaced = config.spaces_within_delimiters();
    let rest_str = |r: &Row, a: bool| match &r.rest {
        Rest::List(items) => {
            let joined = items.join(", ");
            if items.is_empty() {
                "{}".to_owned()
            } else if spaced {
                let fill = if a { list_col - joined.len() } else { 0 };
                format!("{{ {joined}{} }}", " ".repeat(fill))
            } else {
                format!("{{{joined}}}")
            }
        }
        Rest::Name(name, Some(alias)) => {
            let fill = if a { name_col - name.len() } else { 0 };
            format!("{name}{} as {alias}", " ".repeat(fill))
        }
        Rest::Name(name, None) => name.clone(),
    };
    let has_paths = split.iter().any(|(r, a)| *a && !r.path.is_empty());
    let head = |r: &Row, a: bool| {
        if r.path.is_empty() {
            String::new()
        } else if a {
            format!("{}{} :: ", r.path, " ".repeat(path_col - r.path.len()))
        } else {
            format!("{} :: ", r.path)
        }
    };
    let texts: Vec<(String, bool)> = split
        .iter()
        .map(|(r, a)| {
            let lead = if r.path.is_empty() && has_paths && *a {
                // A single segment among rows with paths: it starts at the path column.
                String::new()
            } else {
                head(r, *a)
            };
            (format!("{lead}{}", rest_str(r, *a)), *a)
        })
        .collect();
    let col = texts
        .iter()
        .filter(|(_, a)| *a)
        .map(|(t, _)| t.chars().count())
        .max()
        .unwrap_or(0);
    texts
        .into_iter()
        .map(|(t, a)| {
            let fill = if a { col - t.chars().count() } else { 0 };
            format!("{pad}{t}{} ,", " ".repeat(fill))
        })
        .collect()
}

/// The rows after merging, with the lists that do not fit split by repeating the path, and
/// whether each is aligned.
fn split_rows(rows: Vec<Row>, indent: Indent, config: &Config) -> Vec<(Row, bool)> {
    let rows = merge(rows);
    let min_path = rows
        .iter()
        .filter(|r| !r.path.is_empty())
        .map(|r| r.path.len())
        .min()
        .unwrap_or(0);
    let aligned = |r: &Row| {
        r.path.is_empty()
            || crate::align_cost::USE_PATHS
                .accepts(crate::align_cost::Cost::of([min_path, r.path.len()]))
    };
    let path_col = rows
        .iter()
        .filter(|r| aligned(r))
        .map(|r| r.path.len())
        .max()
        .unwrap_or(0);

    // Split the lists that do not fit, repeating the path.
    let mut split: Vec<(Row, bool)> = Vec::new();
    for r in rows {
        let is_aligned = aligned(&r);
        match r.rest {
            Rest::List(items) if !r.path.is_empty() => {
                let col = if is_aligned { path_col } else { r.path.len() };
                // ` :: { ` and ` } ,`
                let budget = config
                    .max_width()
                    .saturating_sub(indent.width() + col + 6 + 4);
                for chunk in even_split(items, budget) {
                    split.push((
                        Row {
                            path: r.path.clone(),
                            rest: Rest::List(chunk),
                        },
                        is_aligned,
                    ));
                }
            }
            rest => split.push((Row { path: r.path, rest }, is_aligned)),
        }
    }

    split
}

/// Merges adjacent list rows with the same path, so the split below is the same each time.
fn merge(rows: Vec<Row>) -> Vec<Row> {
    // A single name counts as a list of one, so `channel::mpsc :: Receiver` and
    // `channel::mpsc :: UnboundedReceiver` merge like lists do, whatever way they were written.
    let as_list = |rest: &Rest| match rest {
        Rest::List(items) => Some(items.clone()),
        Rest::Name(name, None) => Some(vec![name.clone()]),
        Rest::Name(name, Some(alias)) => Some(vec![format!("{name} as {alias}")]),
    };
    let mut out: Vec<Row> = Vec::with_capacity(rows.len());
    for r in rows {
        if let Some(prev) = out.last_mut() {
            if prev.path == r.path && !r.path.is_empty() {
                if let (Some(mut items), Some(more)) = (as_list(&prev.rest), as_list(&r.rest)) {
                    items.extend(more);
                    sort_items(&mut items);
                    prev.rest = Rest::List(items);
                    continue;
                }
            }
        }
        out.push(r);
    }
    out
}

/// Splits `items` into as few lines of at most `budget` columns as possible, as evenly as
/// possible: the narrowest width that still needs no more lines.
fn even_split(items: Vec<String>, budget: usize) -> Vec<Vec<String>> {
    let rows = greedy(items.clone(), budget).len();
    let widest_item = items.iter().map(|i| i.len()).max().unwrap_or(0);
    let (mut lo, mut hi) = (widest_item, budget.max(widest_item));
    while lo < hi {
        let mid = (lo + hi) / 2;
        if greedy(items.clone(), mid).len() <= rows {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    greedy(items, lo)
}

/// Splits `items` into lines of at most `budget` columns, each taking all that fits.
fn greedy(items: Vec<String>, budget: usize) -> Vec<Vec<String>> {
    let mut chunks: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut used = 0;
    for item in items {
        // 2 = `, `
        if !current.is_empty() && used + 2 + item.len() > budget {
            chunks.push(std::mem::take(&mut current));
            used = 0;
        }
        used += if current.is_empty() { 0 } else { 2 } + item.len();
        current.push(item);
    }
    if !current.is_empty() || chunks.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn render_path(segments: &[crate::imports::UseSegment], config: &Config) -> String {
    segments
        .iter()
        .map(|s| render_kind(&s.kind, config))
        .collect::<Vec<_>>()
        .join("::")
}

/// A tree on one line: `runtime::{ Builder, Handle }`.
fn render(tree: &UseTree, config: &Config) -> String {
    render_path(&tree.path, config)
}

fn render_kind(kind: &UseSegmentKind, config: &Config) -> String {
    let with_alias = |name: &str, alias: &Option<String>| match alias {
        Some(a) => format!("{name} as {a}"),
        None => name.to_owned(),
    };
    match kind {
        UseSegmentKind::Glob => "*".to_owned(),
        UseSegmentKind::Ident(name, alias) => with_alias(name, alias),
        UseSegmentKind::Slf(alias) => with_alias("self", alias),
        UseSegmentKind::Super(alias) => with_alias("super", alias),
        UseSegmentKind::Crate(alias) => with_alias("crate", alias),
        UseSegmentKind::List(items) if items.is_empty() => "{}".to_owned(),
        UseSegmentKind::List(items) => {
            let mut rendered: Vec<String> = items.iter().map(|i| render(i, config)).collect();
            sort_items(&mut rendered);
            let joined = rendered.join(", ");
            if config.spaces_within_delimiters() {
                format!("{{ {joined} }}")
            } else {
                format!("{{{joined}}}")
            }
        }
    }
}

/// The sort key of an import: `self` and `import::*` first, then snake_case names, CamelCase
/// names and UPPER_CASE names, each in byte order: `lock::Mutex, ready, SendError, Sender, Sink`.
fn sort_key(s: &str) -> (u8, u8, String) {
    let first = s == "self" || s.starts_with("self as ") || s.starts_with("import::");
    let name: String = s
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    let class = match name.chars().next() {
        Some(c) if c.is_uppercase() => {
            if name.len() > 1 && !name.chars().any(|c| c.is_lowercase()) {
                2
            } else {
                1
            }
        }
        _ => 0,
    };
    (u8::from(!first), class, s.to_owned())
}

fn sort_items(items: &mut [String]) {
    items.sort_by_cached_key(|s| sort_key(s));
}

/// Width with tabs counted as `tab_spaces`.
fn width(s: &str, config: &Config) -> usize {
    s.chars()
        .map(|c| if c == '\t' { config.tab_spaces() } else { 1 })
        .sum()
}
