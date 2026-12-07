//! Structural formatting (fork only): `structural_blank_lines`.
//!
//! The number of blank lines between two nodes follows from what they are:
//!
//! - Items (in a module, impl or trait): 3 between an item whose body has `LONG_BODY` lines or
//!   more and another item with a body; 2 between other items on several lines (a short body, or
//!   doc comments and attributes on their own lines) or next to one; 0 between one-line items of
//!   the same kind (`use`, `mod x;`, `const`), 1 between one-line items of different kinds.
//! - Imports: 1 between the `mod x;` lines and the `use` statements; 2 after the imports, but 3
//!   before an `impl`, a `trait`, a function or a module with a long body.
//! - Statements: 2 around a block statement (a multi-line `if`, `match`, loop or block, or a
//!   nested multi-line item); 1 around a statement with a delimiter on a line of its own (a struct
//!   literal laid out as a block); 1 after a group of 2 or more `let` statements, before another
//!   statement; otherwise 0 or 1 as written.
//! - At the start of a body: at most 1. Before the closing brace: none, but 1 before a closing
//!   brace or parenthesis with a method call on it, `}.boxed() }`, `).expect( "…" )`
//!   (`align::blank_before_method_closers`).
//! - After a header comment of the file set off from the first item: 3 before an item with a
//!   body, 2 before a one-line item.

use std::mem::{Discriminant, discriminant};

use rustc_ast::ast;
use rustc_span::{BytePos, Span};

use crate::rewrite::Rewrite;
use crate::stmt::Stmt;
use crate::visitor::FmtVisitor;

/// What a node is, as far as blank lines are concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlankNode {
    /// The start of a block, module or impl body.
    Start,
    /// The inner attributes that start a body: `#![ allow( … ) ]`.
    InnerAttrs,
    /// An item that takes more than one line.
    BlockItem,
    /// An `impl`, a trait, a function or a module that takes more than one line.
    MajorItem,
    /// A `use`, and whether it takes more than one line.
    Use(bool),
    /// A module declared on one line: `mod x;`.
    ModDecl,
    /// An item on one line, with the kind of item.
    OneLineItem(Discriminant<ast::ItemKind>),
    /// An item on one line with its attribute, aligned with its neighbours: the attribute name.
    InlineAttrItem(u64),
    /// An associated item on one line, with the kind of item.
    OneLineAssoc(Discriminant<ast::AssocItemKind>),
    /// An item or a function of a trait whose code takes one line, with doc comments or attributes
    /// on lines of their own: no body to set apart.
    OneLineCode,
    /// An item on several lines whose body has fewer than `LONG_BODY` lines: set apart like
    /// `OneLineCode`, but a block in a body of statements.
    SmallItem,
    /// A multi-line `if`, `match`, loop or block, or a multi-line item in a body.
    BlockStmt,
    /// A statement with a delimiter on a line of its own: `let err = X` / `{` / fields / `};`.
    MultiLineStmt,
    /// A `let` statement on one line, with the number of such statements in a row, itself
    /// included.
    Let(usize),
    /// Any other statement.
    Stmt,
}

/// The minimum and maximum number of blank lines between `prev` and `next`. `None` keeps the
/// global bounds, e.g. for the first node of a file.
pub(crate) fn blank_line_bounds(
    prev: Option<BlankNode>,
    next: BlankNode,
) -> Option<(usize, usize)> {
    use BlankNode::*;
    let prev = prev?;
    Some(match (prev, next) {
        // No blank line to start a body (decided).
        (Start, _) => (0, 0),
        // The inner attributes that start a body are set apart from its code (decided).
        (InnerAttrs, _) => (1, 1),
        (BlockStmt, _) | (_, BlockStmt) => (2, 2),
        (MultiLineStmt, _) | (_, MultiLineStmt) => (1, 1),
        // A group of `let` statements is set apart from the code that uses them (decided; corpus
        // 108 of 112 after 2 or more, a single `let` is mixed).
        (Let(n), Stmt) if n >= 2 => (1, 1),
        (Stmt | Let(_), _) | (_, Stmt | Let(_)) => (0, 1),
        // The imports: `mod x;` lines, then `use` statements, then the items.
        (Use(false), Use(false)) | (ModDecl, ModDecl) => (0, 0),
        (ModDecl, Use(_)) | (Use(_), ModDecl) => (1, 1),
        (Use(a), Use(b)) if a || b => (3, 3),
        (Use(_) | ModDecl, MajorItem) => (3, 3),
        (Use(_), _) => (2, 2),
        (_, Use(true)) => (3, 3),
        // 3 keeps blocks apart: between a long body and another block. Next to a one-line item
        // (`type Error = E;`, a `const`) 2 is enough.
        (BlockItem | MajorItem, BlockItem | MajorItem | SmallItem)
        | (SmallItem, BlockItem | MajorItem) => (3, 3),
        (BlockItem | MajorItem, _) | (_, BlockItem | MajorItem) => (2, 2),
        (OneLineCode | SmallItem, _) | (_, OneLineCode | SmallItem) => (2, 2),
        (OneLineItem(a), OneLineItem(b)) if a == b => (0, 0),
        (InlineAttrItem(a), InlineAttrItem(b)) if a == b => (0, 0),
        (OneLineAssoc(a), OneLineAssoc(b)) if a == b => (0, 0),
        _ => (1, 1),
    })
}

/// Whether formatted code has a blank line, outside string literals: `let x =` / blank / value, or
/// a closure body with a blank line in it.
/// Whether a formatted statement has a delimiter on a line of its own:
/// a struct literal or an argument list laid out as a block.
fn has_open_line(code: &str) -> bool {
    let open = |l: &str| matches!(l.trim(), "{" | "(" | "[");
    code.lines().skip(1).any(open)
}

fn has_blank_line(code: &str) -> bool {
    let mut in_str = false;
    let mut prev = ' ';
    let mut prev_line = None;
    for line in code.split('\n') {
        if line.trim().is_empty() && !in_str {
            return true;
        }
        // `align::blank_before_method_closers` adds one later: `}).await`, `).expect( "…" )`.
        let after_open = prev_line.map_or(true, crate::align::opens_delimiter);
        if !in_str && crate::align::method_closer(line) && !after_open {
            return true;
        }
        prev_line = Some(line);
        let code_part = if in_str {
            line
        } else {
            line.split("//").next().unwrap_or("")
        };
        for c in code_part.chars() {
            if c == '"' && prev != '\\' {
                in_str = !in_str;
            }
            prev = c;
        }
    }
    false
}

/// Items whose body has at least this many lines, blank lines included, get 3 blank lines
/// around them; smaller ones 2.
const LONG_BODY: usize = 12;

thread_local! {
    /// `body_lines` of the items already measured in this file, by span and indent: measuring
    /// formats the item, and items nested in items would be formatted again at each level.
    pub(crate) static BODY_LINES: std::cell::RefCell<
        std::collections::HashMap<(BytePos, BytePos, usize), usize>,
    > = Default::default();
}

/// The number of lines between the `{` and the `}` of the body of a formatted item, 0 for a body
/// on one line or no body.
fn body_lines(text: &str) -> usize {
    let lines: Vec<&str> = text.trim_end().lines().map(str::trim).collect();
    let Some(close) = lines.iter().rposition(|l| l.starts_with('}')) else {
        return 0;
    };
    let open = lines[..close]
        .iter()
        .position(|l| !l.starts_with("//") && (*l == "{" || l.ends_with(" {")));
    open.map_or(0, |open| close - open - 1)
}

/// Whether an item is formatted on several lines whatever its source: its braces go on their own
/// line (`brace_style = "AlwaysNextLine"`). Its source may still be on one line.
fn item_has_block(kind: &ast::ItemKind) -> bool {
    match kind {
        ast::ItemKind::Fn(f) => f.body.is_some(),
        ast::ItemKind::Impl(i) => !i.items.is_empty(),
        ast::ItemKind::Trait(t) => !t.items.is_empty(),
        ast::ItemKind::Enum(_, _, def) => !def.variants.is_empty(),
        ast::ItemKind::Struct(_, _, ast::VariantData::Struct { fields, .. })
        | ast::ItemKind::Union(_, _, ast::VariantData::Struct { fields, .. }) => !fields.is_empty(),
        ast::ItemKind::Mod(_, _, ast::ModKind::Loaded(items, ast::Inline::Yes, ..)) => {
            !items.is_empty()
        }
        _ => false,
    }
}

impl<'a> FmtVisitor<'a> {
    /// Whether `span`, extended back to its first attribute, takes more than one line.
    fn spans_lines(&self, attrs: &[ast::Attribute], span: Span) -> bool {
        let lo = attrs
            .iter()
            .map(|attr| attr.span.lo())
            .chain(std::iter::once(span.lo()))
            .min()
            .unwrap_or(span.lo());
        let span = span.with_lo(lo);
        self.snippet_provider
            .span_to_snippet(span)
            .map_or(false, |s| s.contains('\n'))
    }

    pub(crate) fn blank_node_for_item(&self, item: &ast::Item) -> BlankNode {
        if let Some(&key) = self.one_line_impls.get(&item.span.lo()) {
            return BlankNode::InlineAttrItem(key);
        }
        match self.inline_attr_items.get(&item.span.lo()) {
            Some(true) => {
                let name = self.inline_attr_name(item).unwrap_or_default();
                let mut h = std::collections::hash_map::DefaultHasher::new();
                std::hash::Hash::hash(&name, &mut h);
                return BlankNode::InlineAttrItem(std::hash::Hasher::finish(&h));
            }
            // The attribute goes on its own line.
            Some(false) if self.item_code_lines(item) == 1 => return BlankNode::OneLineCode,
            Some(false) if self.item_body_lines(item) < LONG_BODY => {
                return BlankNode::SmallItem;
            }
            Some(false) => return BlankNode::BlockItem,
            None => {}
        }
        // A `use` can be joined to one line or split, so its formatted form decides.
        let multi_line = match &item.kind {
            ast::ItemKind::Use(tree) => self.rewrite_import(item, tree).map_or_else(
                || self.spans_lines(&item.attrs, item.span),
                |s| s.contains('\n'),
            ),
            // A struct may stay on one line (`one_line_struct_def`): format it to know.
            ast::ItemKind::Struct(..) | ast::ItemKind::Union(..)
                if self.config.one_line_struct_def() =>
            {
                self.item_formats_multi_line(item)
            }
            _ if item_has_block(&item.kind) => true,
            // Formatting may join it to one line, e.g. `impl X for Y where … {}`.
            _ if self.spans_lines(&item.attrs, item.span) => self.item_formats_multi_line(item),
            _ => false,
        };
        let major = matches!(
            item.kind,
            ast::ItemKind::Impl(..)
                | ast::ItemKind::Trait(..)
                | ast::ItemKind::Fn(..)
                | ast::ItemKind::Mod(..)
        );
        // Doc comments and attributes on their own lines do not make a body.
        let one_code_line = || !item_has_block(&item.kind) && self.item_code_lines(item) == 1;
        match &item.kind {
            ast::ItemKind::Use(..) => BlankNode::Use(multi_line),
            ast::ItemKind::Mod(..) if !multi_line => BlankNode::ModDecl,
            _ if multi_line && one_code_line() => BlankNode::OneLineCode,
            _ if multi_line && self.item_body_lines(item) < LONG_BODY => BlankNode::SmallItem,
            _ if multi_line && major => BlankNode::MajorItem,
            _ if multi_line => BlankNode::BlockItem,
            _ => BlankNode::OneLineItem(discriminant(&item.kind)),
        }
    }

    pub(crate) fn blank_node_for_assoc_item(
        &self,
        item: &ast::AssocItem,
        visitor_kind: crate::items::ItemVisitorKind,
    ) -> BlankNode {
        // In a trait, a function without a body or with a body on one line: 2 blank lines.
        if let ast::AssocItemKind::Fn(f) = &item.kind {
            let in_trait = matches!(visitor_kind, crate::items::ItemVisitorKind::AssocTraitItem);
            if in_trait && (f.body.is_none() || self.assoc_formats_one_line(item, visitor_kind)) {
                return BlankNode::OneLineCode;
            }
        }
        let has_body = matches!(&item.kind, ast::AssocItemKind::Fn(f) if f.body.is_some());
        if self.spans_lines(&item.attrs, item.span) || has_body {
            let key = (item.span.lo(), item.span.hi(), self.block_indent.width());
            let measure = || body_lines(&self.assoc_formatted(item, visitor_kind));
            match self.cached_body_lines(key, measure) {
                n if n < LONG_BODY => BlankNode::SmallItem,
                _ => BlankNode::BlockItem,
            }
        } else {
            BlankNode::OneLineAssoc(discriminant(&item.kind))
        }
    }

    pub(crate) fn blank_node_for_stmt(&mut self, stmt: &Stmt<'_>) -> BlankNode {
        let is_block = match &stmt.as_ast_node().kind {
            // As formatted, like the items of a module: `fn helper() { … }` takes several lines
            // even when written on one.
            ast::StmtKind::Item(item) => matches!(
                self.blank_node_for_item(item),
                BlankNode::BlockItem
                    | BlankNode::MajorItem
                    | BlankNode::SmallItem
                    | BlankNode::Use(true)
            ),
            ast::StmtKind::Expr(expr) | ast::StmtKind::Semi(expr)
                if matches!(
                    expr.kind,
                    ast::ExprKind::If(..)
                        | ast::ExprKind::Match(..)
                        | ast::ExprKind::Loop(..)
                        | ast::ExprKind::While(..)
                        | ast::ExprKind::ForLoop { .. }
                        | ast::ExprKind::Block(..)
                        | ast::ExprKind::TryBlock(..)
                ) =>
            {
                self.formats_multi_line(stmt)
            }
            // A statement with a blank line in it (`let x =` / blank / value, a chain's root /
            // blank / calls, a closure body) stands apart like a block, so it reads as one.
            ast::StmtKind::Let(..)
            | ast::StmtKind::Expr(..)
            | ast::StmtKind::Semi(..)
            | ast::StmtKind::MacCall(..) => {
                self.config.structural_blank_lines() && {
                    let shape = self.shape();
                    let rewrite = match &stmt.as_ast_node().kind {
                        // A macro statement is not rewritten as a statement (`visit_mac`).
                        ast::StmtKind::MacCall(mac_stmt) => self.with_context(|ctx| {
                            crate::macros::rewrite_macro(
                                &mac_stmt.mac,
                                ctx,
                                shape.saturating_sub_width(1),
                                crate::macros::MacroPosition::Statement,
                            )
                            .ok()
                        }),
                        _ => self.with_context(|ctx| stmt.rewrite(ctx, shape)),
                    };
                    match rewrite {
                        Some(s) if has_blank_line(&s) => return BlankNode::BlockStmt,
                        Some(s) if has_open_line(&s) => return BlankNode::MultiLineStmt,
                        _ => false,
                    }
                }
            }
            _ => false,
        };
        if is_block {
            BlankNode::BlockStmt
        } else if matches!(stmt.as_ast_node().kind, ast::StmtKind::Let(..)) {
            // A blank line as written between two `let` statements starts another group.
            let gap = self.snippet(rustc_span::Span::with_root_ctxt(
                self.last_pos,
                crate::spanned::Spanned::span(stmt).lo(),
            ));
            let lines: Vec<&str> = gap.split('\n').collect();
            let inner = lines.get(1..lines.len().saturating_sub(1)).unwrap_or(&[]);
            let blank = inner.iter().any(|l| l.trim().is_empty());
            match self.blank_prev {
                Some(BlankNode::Let(n)) if !blank => BlankNode::Let(n + 1),
                _ => BlankNode::Let(1),
            }
        } else {
            BlankNode::Stmt
        }
    }

    /// Structural formatting (`one_line_attributes`): which of `items` keep their single attribute
    /// on their line, as `align::layout_inline_attrs` will decide: those next to an item with the
    /// same attribute, both on one line. The blank lines follow from that.
    /// Marks impls of one `type X = …;` that go on one line: those next to an impl with the
    /// same trait and type name (`items::one_line_impl_key`), so they can be aligned.
    pub(crate) fn mark_one_line_impls(&mut self, items: &[&ast::Item]) {
        let (impls, structs, fns) = (
            self.config.one_line_type_impls(),
            self.config.one_line_like_structs(),
            self.config.one_line_like_fns(),
        );
        if !impls && !structs && !fns {
            return;
        }
        let context = self.get_context();
        let keys: Vec<Option<String>> = items
            .iter()
            .map(|i| {
                let impl_key = impls
                    .then(|| crate::items::one_line_impl_key(&context, i))
                    .flatten();
                impl_key
                    .or_else(|| {
                        structs
                            .then(|| crate::items::one_line_struct_key(&context, i))
                            .flatten()
                    })
                    .or_else(|| {
                        fns.then(|| crate::items::one_line_fn_key(&context, i))
                            .flatten()
                    })
            })
            .collect();
        for (k, item) in items.iter().enumerate() {
            let Some(key) = &keys[k] else { continue };
            let same = |j: Option<usize>| {
                j.and_then(|j| keys.get(j))
                    .map_or(false, |n| n.as_ref() == Some(key))
            };
            if same(k.checked_sub(1)) || same(Some(k + 1)) {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                std::hash::Hash::hash(&("impl", key), &mut h);
                self.one_line_impls
                    .insert(item.span.lo(), std::hash::Hasher::finish(&h));
                crate::items::ONE_LINE_IMPLS.with(|s| s.borrow_mut().insert(item.span.lo()));
            }
        }
    }

    pub(crate) fn mark_inline_attr_items(&mut self, items: &[&ast::Item]) {
        if !self.config.one_line_attributes() || !self.config.structural_blank_lines() {
            return;
        }
        let names: Vec<Option<String>> = items.iter().map(|i| self.inline_attr_name(i)).collect();
        for (k, item) in items.iter().enumerate() {
            let Some(name) = &names[k] else { continue };
            let same = |j: Option<usize>| {
                j.and_then(|j| names.get(j))
                    .map_or(false, |n| n.as_ref() == Some(name))
            };
            let keep = same(k.checked_sub(1)) || same(Some(k + 1));
            self.inline_attr_items.insert(item.span.lo(), keep);
        }
    }

    /// The name of the single attribute of an item that formats on one line with it, unless it
    /// always stays inline (`align::INLINE_ATTRS`).
    pub(crate) fn inline_attr_name(&self, item: &ast::Item) -> Option<String> {
        let attrs: Vec<_> = item
            .attrs
            .iter()
            .filter(|a| a.style == ast::AttrStyle::Outer && !a.is_doc_comment())
            .collect();
        // A struct marked to go on one line (`mark_one_line_impls`) has no block.
        let one_line_item = self.one_line_impls.contains_key(&item.span.lo());
        if attrs.len() != 1 || (item_has_block(&item.kind) && !one_line_item) {
            return None;
        }
        let lo = item
            .attrs
            .iter()
            .map(|attr| attr.span.lo())
            .chain(std::iter::once(item.span.lo()))
            .min()
            .unwrap_or(item.span.lo());
        let context = self.get_context();
        let mut visitor = FmtVisitor::from_context(&context);
        // A trial: its warnings would be reported twice.
        visitor.report = crate::FormatReport::new();
        visitor.block_indent = self.block_indent;
        visitor.last_pos = lo;
        visitor.visit_item_inner(item);
        let last = visitor.buffer.trim_end().lines().last()?.to_owned();
        let (name, rest) = crate::align::inline_attr(&last)?;
        let one_line =
            rest.ends_with(';') || rest.ends_with(',') || (one_line_item && rest.ends_with('}'));
        (one_line && !crate::align::INLINE_ATTRS.contains(&name)).then(|| name.to_owned())
    }

    /// Whether `item`, with its attributes, takes more than one line once formatted. Only used for
    /// items without a block body, so the work is small.
    fn item_formats_multi_line(&self, item: &ast::Item) -> bool {
        self.item_formatted(item).trim().contains('\n')
    }

    /// The number of lines of code of an item once formatted, without comments and attributes.
    fn item_code_lines(&self, item: &ast::Item) -> usize {
        let text = self.item_formatted(item);
        // An attribute may still be on the line of the code: `align` moves it later.
        let code = |l: &str| match crate::align::inline_attr(l) {
            Some((_, rest)) => !rest.trim().is_empty(),
            None => !l.starts_with("#["),
        };
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("//") && code(l))
            .count()
    }

    /// `body_lines` of an item, measured once per file.
    fn item_body_lines(&self, item: &ast::Item) -> usize {
        let key = (item.span.lo(), item.span.hi(), self.block_indent.width());
        self.cached_body_lines(key, || body_lines(&self.item_formatted(item)))
    }

    fn cached_body_lines(
        &self,
        key: (BytePos, BytePos, usize),
        measure: impl FnOnce() -> usize,
    ) -> usize {
        if let Some(n) = BODY_LINES.with(|c| c.borrow().get(&key).copied()) {
            return n;
        }
        let n = measure();
        BODY_LINES.with(|c| c.borrow_mut().insert(key, n));
        n
    }

    /// An item formatted alone, with its attributes.
    fn item_formatted(&self, item: &ast::Item) -> String {
        let lo = item
            .attrs
            .iter()
            .map(|attr| attr.span.lo())
            .chain(std::iter::once(item.span.lo()))
            .min()
            .unwrap_or(item.span.lo());
        let context = self.get_context();
        let mut visitor = FmtVisitor::from_context(&context);
        // A trial: its warnings would be reported twice.
        visitor.report = crate::FormatReport::new();
        visitor.block_indent = self.block_indent;
        visitor.last_pos = lo;
        // Not `visit_item`: that would classify the item again.
        visitor.visit_item_inner(item);
        std::mem::take(&mut visitor.buffer)
    }

    /// Whether an associated item takes one line of code once formatted, apart from its doc
    /// comments and attributes.
    fn assoc_formats_one_line(
        &self,
        item: &ast::AssocItem,
        visitor_kind: crate::items::ItemVisitorKind,
    ) -> bool {
        let code = self
            .assoc_formatted(item, visitor_kind)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("//") && !l.starts_with("#["))
            .count();
        code == 1
    }

    /// An associated item formatted alone, with its attributes.
    fn assoc_formatted(
        &self,
        item: &ast::AssocItem,
        visitor_kind: crate::items::ItemVisitorKind,
    ) -> String {
        let context = self.get_context();
        let mut visitor = FmtVisitor::from_context(&context);
        // A trial: its warnings would be reported twice.
        visitor.report = crate::FormatReport::new();
        visitor.block_indent = self.block_indent;
        // Doc comments and attributes start before the item's span.
        let first_attr = item.attrs.iter().map(|a| a.span.lo()).min();
        visitor.last_pos = first_attr.map_or(item.span.lo(), |a| a.min(item.span.lo()));
        visitor.visit_assoc_item_for_blank_lines(item, visitor_kind);
        std::mem::take(&mut visitor.buffer)
    }

    /// Whether `stmt` takes more than one line once formatted. Formatting can join or split
    /// blocks (`one_line_simple_blocks`), so the source is not a reliable guide.
    fn formats_multi_line(&mut self, stmt: &Stmt<'_>) -> bool {
        if !self.config.structural_blank_lines() {
            return false;
        }
        let shape = self.shape();
        self.with_context(|ctx| stmt.rewrite(ctx, shape))
            .map_or(true, |s| s.contains('\n'))
    }

    /// Called when a node is about to be visited: sets the blank lines for the gap before it.
    pub(crate) fn begin_blank_node(&mut self, node: BlankNode) {
        if self.config.structural_blank_lines() {
            self.blank_bounds = blank_line_bounds(self.blank_prev, node);
            self.blank_next = Some(node);
        }
    }

    /// Called when a node has been visited.
    pub(crate) fn end_blank_node(&mut self, node: BlankNode) {
        self.blank_prev = Some(node);
        self.blank_bounds = None;
        self.blank_next = None;
    }
}
