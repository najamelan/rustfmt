//! Rewrite a list some items with overflow.

use std::cmp::min;
use std::collections::HashSet;

use itertools::Itertools;
use rustc_ast::ast;
use rustc_ast::token::Delimiter;
use rustc_span::Span;
use tracing::debug;

use crate::closures;
use crate::config::StyleEdition;
use crate::config::{Config, lists::*};
use crate::expr::{
    can_be_overflowed_expr, is_every_expr_simple, is_method_call, is_nested_call, is_simple_expr,
    rewrite_cond,
};
use crate::lists::{
    ListFormatting, ListItem, Separator, definitive_tactic, itemize_list, write_list,
};
use crate::macros::MacroArg;
use crate::patterns::{TuplePatField, can_be_overflowed_pat};
use crate::rewrite::{Rewrite, RewriteContext, RewriteError, RewriteErrorExt, RewriteResult};
use crate::shape::Shape;
use crate::source_map::SpanUtils;
use crate::spanned::Spanned;
use crate::types::{SegmentParam, can_be_overflowed_type};
use crate::utils::{count_newlines, extra_offset, first_line_width, last_line_width, mk_sp};

/// A list of `format!`-like macros, that take a long format string and a list of arguments to
/// format.
///
/// Organized as a list of `(&str, usize)` tuples, giving the name of the macro and the number of
/// arguments before the format string (none for `format!("format", ...)`, one for `assert!(result,
/// "format", ...)`, two for `assert_eq!(left, right, "format", ...)`).
const SPECIAL_CASE_MACROS: &[(&str, usize)] = &[
    // format! like macros
    // From the Rust Standard Library.
    ("eprint!", 0),
    ("eprintln!", 0),
    ("format!", 0),
    ("format_args!", 0),
    ("print!", 0),
    ("println!", 0),
    ("panic!", 0),
    ("unreachable!", 0),
    // From the `log` crate.
    ("debug!", 0),
    ("error!", 0),
    ("info!", 0),
    ("warn!", 0),
    // write! like macros
    ("assert!", 1),
    ("debug_assert!", 1),
    ("write!", 1),
    ("writeln!", 1),
    // assert_eq! like macros
    ("assert_eq!", 2),
    ("assert_ne!", 2),
    ("debug_assert_eq!", 2),
    ("debug_assert_ne!", 2),
];

/// Additional special case macros for version 2; these are separated to avoid breaking changes in
/// version 1.
const SPECIAL_CASE_MACROS_V2: &[(&str, usize)] = &[
    // From the `log` crate.
    ("trace!", 0),
];

const SPECIAL_CASE_ATTR: &[(&str, usize)] = &[
    // From the `failure` crate.
    ("fail", 0),
];

#[derive(Debug)]
pub(crate) enum OverflowableItem<'a> {
    Expr(&'a ast::Expr),
    GenericParam(&'a ast::GenericParam),
    MacroArg(&'a MacroArg),
    MetaItemInner(&'a ast::MetaItemInner),
    SegmentParam(&'a SegmentParam<'a>),
    FieldDef(&'a ast::FieldDef),
    TuplePatField(&'a TuplePatField<'a>),
    Ty(&'a ast::Ty),
    Pat(&'a ast::Pat),
    PreciseCapturingArg(&'a ast::PreciseCapturingArg),
}

impl<'a> Rewrite for OverflowableItem<'a> {
    fn rewrite(&self, context: &RewriteContext<'_>, shape: Shape) -> Option<String> {
        self.map(|item| item.rewrite(context, shape))
    }

    fn rewrite_result(&self, context: &RewriteContext<'_>, shape: Shape) -> RewriteResult {
        self.map(|item| item.rewrite_result(context, shape))
    }
}

impl<'a> Spanned for OverflowableItem<'a> {
    fn span(&self) -> Span {
        self.map(|item| item.span())
    }
}

impl<'a> OverflowableItem<'a> {
    fn has_attrs(&self) -> bool {
        match self {
            OverflowableItem::Expr(ast::Expr { attrs, .. })
            | OverflowableItem::GenericParam(ast::GenericParam { attrs, .. }) => !attrs.is_empty(),
            OverflowableItem::FieldDef(ast::FieldDef { attrs, .. }) => !attrs.is_empty(),
            OverflowableItem::MacroArg(MacroArg::Expr(expr)) => !expr.attrs.is_empty(),
            OverflowableItem::MacroArg(MacroArg::Item(item)) => !item.attrs.is_empty(),
            _ => false,
        }
    }

    pub(crate) fn map<F, T>(&self, f: F) -> T
    where
        F: Fn(&dyn IntoOverflowableItem<'a>) -> T,
    {
        match self {
            OverflowableItem::Expr(expr) => f(*expr),
            OverflowableItem::GenericParam(gp) => f(*gp),
            OverflowableItem::MacroArg(macro_arg) => f(*macro_arg),
            OverflowableItem::MetaItemInner(nmi) => f(*nmi),
            OverflowableItem::SegmentParam(sp) => f(*sp),
            OverflowableItem::FieldDef(sf) => f(*sf),
            OverflowableItem::TuplePatField(pat) => f(*pat),
            OverflowableItem::Ty(ty) => f(*ty),
            OverflowableItem::Pat(pat) => f(*pat),
            OverflowableItem::PreciseCapturingArg(arg) => f(*arg),
        }
    }

    pub(crate) fn is_simple(&self) -> bool {
        match self {
            OverflowableItem::Expr(expr) => is_simple_expr(expr),
            OverflowableItem::MacroArg(MacroArg::Keyword(..)) => true,
            OverflowableItem::MacroArg(MacroArg::Expr(expr)) => is_simple_expr(expr),
            OverflowableItem::MetaItemInner(meta_item_inner) => match meta_item_inner {
                ast::MetaItemInner::Lit(..) => true,
                ast::MetaItemInner::MetaItem(ref meta_item) => {
                    matches!(meta_item.kind, ast::MetaItemKind::Word)
                }
            },
            // FIXME: Why don't we consider `SegmentParam` to be simple?
            // FIXME: If we also fix `SegmentParam`, then we should apply the same
            // heuristic to `PreciseCapturingArg`.
            _ => false,
        }
    }

    pub(crate) fn is_expr(&self) -> bool {
        matches!(
            self,
            OverflowableItem::Expr(..) | OverflowableItem::MacroArg(MacroArg::Expr(..))
        )
    }

    pub(crate) fn is_nested_call(&self) -> bool {
        match self {
            OverflowableItem::Expr(expr) => is_nested_call(expr),
            OverflowableItem::MacroArg(MacroArg::Expr(expr)) => is_nested_call(expr),
            _ => false,
        }
    }

    pub(crate) fn to_expr(&self) -> Option<&'a ast::Expr> {
        match self {
            OverflowableItem::Expr(expr) => Some(expr),
            OverflowableItem::MacroArg(MacroArg::Expr(ref expr)) => Some(expr),
            _ => None,
        }
    }

    pub(crate) fn can_be_overflowed(&self, context: &RewriteContext<'_>, len: usize) -> bool {
        match self {
            OverflowableItem::Expr(expr) => can_be_overflowed_expr(context, expr, len),
            OverflowableItem::MacroArg(macro_arg) => match macro_arg {
                MacroArg::Expr(ref expr) => can_be_overflowed_expr(context, expr, len),
                MacroArg::Ty(ref ty) => can_be_overflowed_type(context, ty, len),
                MacroArg::Pat(..) => false,
                MacroArg::Item(..) => len == 1,
                MacroArg::Keyword(..) => false,
            },
            OverflowableItem::MetaItemInner(meta_item_inner) if len == 1 => match meta_item_inner {
                ast::MetaItemInner::Lit(..) => false,
                ast::MetaItemInner::MetaItem(..) => true,
            },
            OverflowableItem::SegmentParam(SegmentParam::Type(ty)) => {
                can_be_overflowed_type(context, ty, len)
            }
            OverflowableItem::TuplePatField(pat) => can_be_overflowed_pat(context, pat, len),
            OverflowableItem::Ty(ty) => can_be_overflowed_type(context, ty, len),
            _ => false,
        }
    }

    fn special_cases(&self, config: &Config) -> impl Iterator<Item = &(&'static str, usize)> {
        let base_cases = match self {
            OverflowableItem::MacroArg(..) => SPECIAL_CASE_MACROS,
            OverflowableItem::MetaItemInner(..) => SPECIAL_CASE_ATTR,
            _ => &[],
        };
        let additional_cases = match self {
            OverflowableItem::MacroArg(..)
                if config.style_edition() >= StyleEdition::Edition2024 =>
            {
                SPECIAL_CASE_MACROS_V2
            }
            _ => &[],
        };
        base_cases.iter().chain(additional_cases)
    }
}

pub(crate) trait IntoOverflowableItem<'a>: Rewrite + Spanned {
    fn into_overflowable_item(&'a self) -> OverflowableItem<'a>;
}

impl<'a, T: 'a + IntoOverflowableItem<'a>> IntoOverflowableItem<'a> for Box<T> {
    fn into_overflowable_item(&'a self) -> OverflowableItem<'a> {
        (**self).into_overflowable_item()
    }
}

macro_rules! impl_into_overflowable_item_for_ast_node {
    ($($ast_node:ident),*) => {
        $(
            impl<'a> IntoOverflowableItem<'a> for ast::$ast_node {
                fn into_overflowable_item(&'a self) -> OverflowableItem<'a> {
                    OverflowableItem::$ast_node(self)
                }
            }
        )*
    }
}

macro_rules! impl_into_overflowable_item_for_rustfmt_types {
    ([$($ty:ident),*], [$($ty_with_lifetime:ident),*]) => {
        $(
            impl<'a> IntoOverflowableItem<'a> for $ty {
                fn into_overflowable_item(&'a self) -> OverflowableItem<'a> {
                    OverflowableItem::$ty(self)
                }
            }
        )*
        $(
            impl<'a> IntoOverflowableItem<'a> for $ty_with_lifetime<'a> {
                fn into_overflowable_item(&'a self) -> OverflowableItem<'a> {
                    OverflowableItem::$ty_with_lifetime(self)
                }
            }
        )*
    }
}

impl_into_overflowable_item_for_ast_node!(
    Expr,
    GenericParam,
    MetaItemInner,
    FieldDef,
    Ty,
    Pat,
    PreciseCapturingArg
);
impl_into_overflowable_item_for_rustfmt_types!([MacroArg], [SegmentParam, TuplePatField]);

pub(crate) fn into_overflowable_list<'a, T>(
    iter: impl Iterator<Item = &'a T>,
) -> impl Iterator<Item = OverflowableItem<'a>>
where
    T: 'a + IntoOverflowableItem<'a>,
{
    iter.map(|x| IntoOverflowableItem::into_overflowable_item(x))
}

pub(crate) fn rewrite_with_parens<'a, T: 'a + IntoOverflowableItem<'a>>(
    context: &'a RewriteContext<'_>,
    ident: &'a str,
    items: impl Iterator<Item = &'a T>,
    shape: Shape,
    span: Span,
    item_max_width: usize,
    force_separator_tactic: Option<SeparatorTactic>,
) -> RewriteResult {
    Context::new(
        context,
        items,
        ident,
        shape,
        span,
        "(",
        ")",
        item_max_width,
        force_separator_tactic,
        None,
    )
    .rewrite(shape)
}

pub(crate) fn rewrite_with_angle_brackets<'a, T: 'a + IntoOverflowableItem<'a>>(
    context: &'a RewriteContext<'_>,
    ident: &'a str,
    items: impl Iterator<Item = &'a T>,
    shape: Shape,
    span: Span,
) -> RewriteResult {
    Context::new(
        context,
        items,
        ident,
        shape,
        span,
        "<",
        ">",
        context.config.max_width(),
        None,
        None,
    )
    .rewrite(shape)
}

pub(crate) fn rewrite_with_square_brackets<'a, T: 'a + IntoOverflowableItem<'a>>(
    context: &'a RewriteContext<'_>,
    name: &'a str,
    items: impl Iterator<Item = &'a T>,
    shape: Shape,
    span: Span,
    force_separator_tactic: Option<SeparatorTactic>,
    delim_token: Option<Delimiter>,
) -> RewriteResult {
    let (lhs, rhs) = match delim_token {
        Some(Delimiter::Parenthesis) => ("(", ")"),
        Some(Delimiter::Brace) => ("{", "}"),
        _ => ("[", "]"),
    };
    Context::new(
        context,
        items,
        name,
        shape,
        span,
        lhs,
        rhs,
        context.config.array_width(),
        force_separator_tactic,
        Some(("[", "]")),
    )
    .rewrite(shape)
}

struct Context<'a> {
    context: &'a RewriteContext<'a>,
    items: Vec<OverflowableItem<'a>>,
    ident: &'a str,
    prefix: &'static str,
    suffix: &'static str,
    one_line_shape: Shape,
    nested_shape: Shape,
    span: Span,
    item_max_width: usize,
    one_line_width: usize,
    force_separator_tactic: Option<SeparatorTactic>,
    custom_delims: Option<(&'a str, &'a str)>,
    // Structural formatting: put a space inside the delimiters when the list is written on one
    // line.
    spaced: bool,
    // Structural formatting (`call_args_vertical`): `(` on its own line when the arguments are
    // vertical.
    paren_next_line: bool,
}

/// Structural formatting (`call_args_vertical`): a call with at least this many arguments is
/// written one argument per line…
const VERTICAL_MIN_ARGS: usize = 4;
/// …when its arguments together, on one line, are at least this many characters.
const VERTICAL_MIN_CHARS: usize = 57;

thread_local! {
    /// The spans of calls that are directly an argument of a call being formatted. The length
    /// rule of `call_args_vertical` does not apply to those: `f( &format!( … ) )` stays as it is.
    static DIRECT_CALL_ARGS: std::cell::RefCell<Vec<Span>> = const {
        std::cell::RefCell::new(Vec::new())
    };
}

thread_local! {
    /// The bodies of match arms aligned with their neighbours: a call there is not forced one
    /// argument per line (`aligned_arm_runs`).
    static RELAXED_VERTICAL: std::cell::RefCell<Vec<Span>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Formats with `f`, the call that is `body` not forced one argument per line.
pub(crate) fn with_relaxed_vertical<T>(body: Span, f: impl FnOnce() -> T) -> T {
    RELAXED_VERTICAL.with(|r| r.borrow_mut().push(body));
    let result = f();
    RELAXED_VERTICAL.with(|r| r.borrow_mut().pop());
    result
}

thread_local! {
    /// The tuple patterns of the match arm being formatted, which are spaced (structural
    /// formatting): they are aligned with their neighbours, `( &Method::GET, "/" ) |`.
    static ARM_TUPLES: std::cell::RefCell<Vec<Span>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Formats a match arm pattern with `f`, its tuple patterns spaced.
pub(crate) fn with_arm_tuples<T>(pat: &ast::Pat, f: impl FnOnce() -> T) -> T {
    let alts = match &pat.kind {
        ast::PatKind::Or(alts) => alts.iter().collect(),
        _ => vec![pat],
    };
    let spans: Vec<Span> = alts
        .into_iter()
        .filter(|p| matches!(p.kind, ast::PatKind::Tuple(..)))
        .map(|p| p.span)
        .collect();
    let n = spans.len();
    ARM_TUPLES.with(|t| t.borrow_mut().extend(spans));
    let result = f();
    ARM_TUPLES.with(|t| {
        let mut t = t.borrow_mut();
        let len = t.len();
        t.truncate(len - n);
    });
    result
}

thread_local! {
    /// The spans of the arguments of the calls being formatted, with how many calls deep they
    /// are, for `is_nested_call_arg`.
    static CALL_ARGS: std::cell::RefCell<Vec<(Span, usize)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// How many calls deep the call being formatted is.
    static CALL_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Structural formatting (`call_args_vertical`): whether `span` is an argument of a call that is
/// itself an argument of a call. A chain there splits at the length that makes arguments vertical,
/// so it does not end in a run of closers: `Box::new( future::ok( Response::builder()…unwrap() )
/// )`.
pub(crate) fn is_nested_call_arg(span: Span) -> bool {
    CALL_ARGS.with(|spans| spans.borrow().iter().any(|(s, d)| *s == span && *d >= 2))
}

/// Whether `span` is an argument of a call being formatted.
pub(crate) fn is_call_arg(span: Span) -> bool {
    CALL_ARGS.with(|spans| spans.borrow().iter().any(|(s, _)| *s == span))
}

/// Marks the start and the end of a chain argument on several lines in a vertical argument
/// list, which `space_chain_args` replaces by blank lines.
const CHAIN_ARG_START: char = '\u{E000}';
const CHAIN_ARG_END: char = '\u{E001}';

/// Structural formatting: a chain argument on several lines in a vertical argument list is set
/// apart by a blank line before it and one after it, unless it is the first or the last argument:
///
/// ```text
/// (
///    None,
///
///    framed
///       .next()
///       .expect( "receive" ),
/// )
/// ```
fn space_chain_args(items_str: &str) -> String {
    let lines: Vec<&str> = items_str.split('\n').collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 4);
    for (k, line) in lines.iter().enumerate() {
        if line.contains(CHAIN_ARG_START) && k > 0 && out.last().map_or(false, |l| !l.is_empty()) {
            out.push(String::new());
        }
        out.push(line.replace([CHAIN_ARG_START, CHAIN_ARG_END], ""));
        if line.contains(CHAIN_ARG_END) && k + 1 < lines.len() {
            out.push(String::new());
        }
    }
    out.join("\n")
}

/// The length of a chain that is a call argument above which it splits (`is_call_arg`).
pub(crate) const ARG_CHAIN_MAX_CHARS: usize = VERTICAL_MIN_CHARS;

/// Macros that accept a trailing comma, so one can be added when their arguments are vertical.
const TRAILING_COMMA_MACROS: &[&str] = &[
    "assert!",
    "assert_eq!",
    "assert_ne!",
    "debug_assert!",
    "debug_assert_eq!",
    "debug_assert_ne!",
    "eprint!",
    "eprintln!",
    "format!",
    "format_args!",
    "panic!",
    "print!",
    "println!",
    "todo!",
    "unimplemented!",
    "unreachable!",
    "write!",
    "writeln!",
    // log and tracing
    "trace!",
    "debug!",
    "info!",
    "warn!",
    "error!",
    "event!",
    "span!",
    "trace_span!",
    "debug_span!",
    "info_span!",
    "warn_span!",
    "error_span!",
];

/// The expression of a call argument, if it is an expression.
fn item_expr<'b>(item: &OverflowableItem<'b>) -> Option<&'b ast::Expr> {
    match item {
        OverflowableItem::Expr(expr) => Some(expr),
        OverflowableItem::MacroArg(MacroArg::Expr(expr)) => Some(expr),
        _ => None,
    }
}

/// The call in an argument like `&format!( … )` or `foo( … )?`.
fn direct_call(mut expr: &ast::Expr) -> Option<Span> {
    loop {
        match &expr.kind {
            ast::ExprKind::AddrOf(_, _, inner)
            | ast::ExprKind::Unary(_, inner)
            | ast::ExprKind::Paren(inner)
            | ast::ExprKind::Try(inner)
            | ast::ExprKind::Await(inner, _)
            | ast::ExprKind::Cast(inner, _) => expr = inner,
            ast::ExprKind::Call(..)
            | ast::ExprKind::MethodCall(..)
            | ast::ExprKind::MacCall(..) => {
                return Some(expr.span);
            }
            _ => return None,
        }
    }
}

/// Structural formatting (`call_args_vertical`): whether the arguments of a call go one per line,
/// whatever their width: when there are many and they are long, unless the call is itself an
/// argument of a call.
fn force_vertical(
    context: &RewriteContext<'_>,
    ident: &str,
    items: &[OverflowableItem<'_>],
    span: Span,
) -> bool {
    if items.len() < VERTICAL_MIN_ARGS {
        return false;
    }
    let relaxed = RELAXED_VERTICAL.with(|r| {
        r.borrow()
            .iter()
            .any(|s| s.contains(span) && s.hi() == span.hi())
    });
    if relaxed {
        return false;
    }
    let nested = DIRECT_CALL_ARGS.with(|spans| {
        spans
            .borrow()
            .iter()
            .any(|s| s.contains(span) && s.hi() == span.hi())
    });
    let chars: usize = items
        .iter()
        .filter_map(item_expr)
        .map(|e| context.snippet(e.span).split_whitespace().join(" ").len())
        .sum();
    !nested && !ident.is_empty() && chars >= VERTICAL_MIN_CHARS
}

impl<'a> Context<'a> {
    fn new<T: 'a + IntoOverflowableItem<'a>>(
        context: &'a RewriteContext<'_>,
        items: impl Iterator<Item = &'a T>,
        ident: &'a str,
        shape: Shape,
        span: Span,
        prefix: &'static str,
        suffix: &'static str,
        item_max_width: usize,
        force_separator_tactic: Option<SeparatorTactic>,
        custom_delims: Option<(&'a str, &'a str)>,
    ) -> Context<'a> {
        let items: Vec<_> = into_overflowable_list(items).collect();
        let arm_tuple = ARM_TUPLES.with(|t| t.borrow().contains(&span));
        let spaced = custom_delims.is_none()
            && (structural_spaced(context, prefix, ident, &items)
                || arm_tuple && context.config.spaces_within_delimiters());
        // Width of the inner spaces, one on each side.
        let pad = if spaced { 1 } else { 0 };

        let paren_next_line = context.config.call_args_vertical()
            && prefix == "("
            && custom_delims.is_none()
            && !ident.trim().is_empty()
            && !items.is_empty()
            && (items.iter().all(|i| item_expr(i).is_some())
                || items
                    .iter()
                    .all(|i| matches!(i, OverflowableItem::MetaItemInner(..))));
        // Attribute lists are only split when they don't fit.
        let vertical = paren_next_line
            && items.iter().all(|i| item_expr(i).is_some())
            && force_vertical(context, ident.trim(), &items, span);

        let used_width = extra_offset(ident, shape);
        // 1 = `()`
        let one_line_width = if vertical {
            0
        } else {
            shape.width.saturating_sub(used_width + 2 + 2 * pad)
        };

        // 1 = "(" or ")"
        let one_line_shape = shape
            .offset_left_opt(last_line_width(ident, context.config.tab_spaces()) + 1 + pad)
            .and_then(|shape| shape.sub_width_opt(1 + pad))
            .unwrap_or(Shape { width: 0, ..shape });
        let nested_shape = shape_from_indent_style(context, shape, used_width + 2, used_width + 1);
        Context {
            context,
            items,
            ident,
            one_line_shape,
            nested_shape,
            span,
            prefix,
            suffix,
            item_max_width,
            one_line_width,
            force_separator_tactic,
            custom_delims,
            spaced,
            paren_next_line,
        }
    }

    fn last_item(&self) -> Option<&OverflowableItem<'_>> {
        self.items.last()
    }

    fn items_span(&self) -> Span {
        let span_lo = self
            .context
            .snippet_provider
            .span_after(self.span, self.prefix);
        mk_sp(span_lo, self.span.hi())
    }

    fn rewrite_last_item_with_overflow(
        &self,
        last_list_item: &mut ListItem,
        shape: Shape,
    ) -> Option<String> {
        let last_item = self.last_item()?;
        let rewrite = match last_item {
            OverflowableItem::Expr(expr) => {
                match expr.kind {
                    // When overflowing the closure which consists of a single control flow
                    // expression, force to use block if its condition uses multi line.
                    ast::ExprKind::Closure(..) => {
                        // If the argument consists of multiple closures, we do not overflow
                        // the last closure.
                        if closures::args_have_many_closure(&self.items) {
                            None
                        } else {
                            closures::rewrite_last_closure(self.context, expr, shape).ok()
                        }
                    }

                    // When overflowing the expressions which consists of a control flow
                    // expression, avoid condition to use multi line.
                    ast::ExprKind::If(..)
                    | ast::ExprKind::ForLoop { .. }
                    | ast::ExprKind::Loop(..)
                    | ast::ExprKind::While(..)
                    | ast::ExprKind::Match(..) => {
                        let multi_line = rewrite_cond(self.context, expr, shape)
                            .map_or(false, |cond| cond.contains('\n'));

                        if multi_line {
                            None
                        } else {
                            expr.rewrite(self.context, shape)
                        }
                    }

                    _ => expr.rewrite(self.context, shape),
                }
            }
            item => item.rewrite(self.context, shape),
        };

        if let Some(rewrite) = rewrite {
            // splitn(2, *).next().unwrap() is always safe.
            let rewrite_first_line = Ok(rewrite.splitn(2, '\n').next().unwrap().to_owned());
            last_list_item.item = rewrite_first_line;
            Some(rewrite)
        } else {
            None
        }
    }

    fn default_tactic(&self, list_items: &[ListItem]) -> DefinitiveListTactic {
        definitive_tactic(
            list_items,
            ListTactic::LimitedHorizontalVertical(self.item_max_width),
            Separator::Comma,
            self.one_line_width,
        )
    }

    fn try_overflow_last_item(&self, list_items: &mut Vec<ListItem>) -> DefinitiveListTactic {
        // 1 = "("
        let combine_arg_with_callee = self.items.len() == 1
            && self.items[0].is_expr()
            && !self.items[0].has_attrs()
            && self.ident.len() < self.context.config.tab_spaces();
        let overflow_last = combine_arg_with_callee || can_be_overflowed(self.context, &self.items);

        // Replace the last item with its first line to see if it fits with
        // first arguments.
        let placeholder = if overflow_last {
            let old_value = self.context.force_one_line_chain.get();
            match self.last_item() {
                Some(OverflowableItem::Expr(expr))
                    if !combine_arg_with_callee && is_method_call(expr) =>
                {
                    self.context.force_one_line_chain.replace(true);
                }
                Some(OverflowableItem::MacroArg(MacroArg::Expr(expr)))
                    if !combine_arg_with_callee
                        && is_method_call(expr)
                        && self.context.config.style_edition() >= StyleEdition::Edition2024 =>
                {
                    self.context.force_one_line_chain.replace(true);
                }
                _ => (),
            }
            let result = last_item_shape(
                &self.items,
                list_items,
                self.one_line_shape,
                self.item_max_width,
            )
            .and_then(|arg_shape| {
                self.rewrite_last_item_with_overflow(
                    &mut list_items[self.items.len() - 1],
                    arg_shape,
                )
            });
            self.context.force_one_line_chain.replace(old_value);
            result
        } else {
            None
        };

        let mut tactic = definitive_tactic(
            &*list_items,
            ListTactic::LimitedHorizontalVertical(self.item_max_width),
            Separator::Comma,
            self.one_line_width,
        );

        // Replace the stub with the full overflowing last argument if the rewrite
        // succeeded and its first line fits with the other arguments.
        match (overflow_last, tactic, placeholder) {
            (true, DefinitiveListTactic::Horizontal, Some(ref overflowed))
                if self.items.len() == 1 =>
            {
                // When we are rewriting a nested function call, we restrict the
                // budget for the inner function to avoid them being deeply nested.
                // However, when the inner function has a prefix or a suffix
                // (e.g., `foo() as u32`), this budget reduction may produce poorly
                // formatted code, where a prefix or a suffix being left on its own
                // line. Here we explicitly check those cases.
                if count_newlines(overflowed) == 1 {
                    let rw = self
                        .items
                        .last()
                        .and_then(|last_item| last_item.rewrite(self.context, self.nested_shape));
                    let no_newline = rw.as_ref().map_or(false, |s| !s.contains('\n'));
                    if no_newline {
                        list_items[self.items.len() - 1].item = rw.unknown_error();
                    } else {
                        list_items[self.items.len() - 1].item = Ok(overflowed.to_owned());
                    }
                } else {
                    list_items[self.items.len() - 1].item = Ok(overflowed.to_owned());
                }
            }
            (true, DefinitiveListTactic::Horizontal, placeholder @ Some(..)) => {
                list_items[self.items.len() - 1].item = placeholder.unknown_error();
            }
            _ if !self.items.is_empty() => {
                list_items[self.items.len() - 1].item = self
                    .items
                    .last()
                    .and_then(|last_item| last_item.rewrite(self.context, self.nested_shape))
                    .unknown_error();

                // Use horizontal layout for a function with a single argument as long as
                // everything fits in a single line.
                // `self.one_line_width == 0` means vertical layout is forced.
                if self.items.len() == 1
                    && self.one_line_width != 0
                    && !list_items[0].has_comment()
                    && !list_items[0].inner_as_ref().contains('\n')
                    && crate::lists::total_item_width(&list_items[0]) <= self.one_line_width
                {
                    tactic = DefinitiveListTactic::Horizontal;
                } else {
                    tactic = self.default_tactic(list_items);

                    if tactic == DefinitiveListTactic::Vertical {
                        if let Some((all_simple, num_args_before)) =
                            maybe_get_args_offset(self.ident, &self.items, &self.context.config)
                        {
                            let one_line = all_simple
                                && definitive_tactic(
                                    &list_items[..num_args_before],
                                    ListTactic::HorizontalVertical,
                                    Separator::Comma,
                                    self.nested_shape.width,
                                ) == DefinitiveListTactic::Horizontal
                                && definitive_tactic(
                                    &list_items[num_args_before + 1..],
                                    ListTactic::HorizontalVertical,
                                    Separator::Comma,
                                    self.nested_shape.width,
                                ) == DefinitiveListTactic::Horizontal;

                            if one_line {
                                tactic = DefinitiveListTactic::SpecialMacro(num_args_before);
                            };
                        } else if is_every_expr_simple(&self.items)
                            && no_long_items(
                                list_items,
                                self.context.config.short_array_element_width_threshold(),
                            )
                        {
                            tactic = DefinitiveListTactic::Mixed;
                        }
                    }
                }
            }
            _ => (),
        }

        tactic
    }

    fn rewrite_items(&self) -> Result<(bool, String), RewriteError> {
        let span = self.items_span();
        debug!("items: {:?}", self.items);

        let items = itemize_list(
            self.context.snippet_provider,
            self.items.iter(),
            self.suffix,
            ",",
            |item| item.span().lo(),
            |item| item.span().hi(),
            |item| item.rewrite_result(self.context, self.nested_shape),
            span.lo(),
            span.hi(),
            true,
        );
        let mut list_items: Vec<_> = items.collect();

        debug!("items: {list_items:?}");

        // Try letting the last argument overflow to the next line with block
        // indentation. If its first line fits on one line with the other arguments,
        // we format the function arguments horizontally.
        let tactic = self.try_overflow_last_item(&mut list_items);
        if self.paren_next_line && tactic == DefinitiveListTactic::Vertical {
            for (k, list_item) in list_items.iter_mut().enumerate() {
                let is_chain = self.items.get(k).and_then(item_expr).map_or(false, |e| {
                    matches!(
                        e.kind,
                        ast::ExprKind::MethodCall(..)
                            | ast::ExprKind::Await(..)
                            | ast::ExprKind::Field(..)
                            | ast::ExprKind::Try(..)
                    )
                });
                if let Ok(s) = &mut list_item.item {
                    let split = s
                        .lines()
                        .nth(1)
                        .map_or(false, |l| l.trim_start().starts_with('.'));
                    if is_chain && split {
                        *s = format!("{CHAIN_ARG_START}{s}{CHAIN_ARG_END}");
                    }
                }
            }
        }
        let comma_macro = TRAILING_COMMA_MACROS.contains(&self.ident.trim());
        let trailing_separator = if self.paren_next_line && self.items.len() == 1 {
            // Structural formatting: a single argument on its own line has no comma: `(\n\targ\n)`.
            SeparatorTactic::Never
        } else if self.paren_next_line && (comma_macro || !self.ident.trim().ends_with('!')) {
            // Structural formatting: a vertical list ends with a comma, also in attributes and in
            // format-like macros. Other macros keep what is written: they may not accept one.
            SeparatorTactic::Vertical
        } else if let Some(tactic) = self.force_separator_tactic {
            tactic
        } else if !self.context.use_block_indent() {
            SeparatorTactic::Never
        } else {
            self.context.config.trailing_comma()
        };
        let ends_with_newline = match tactic {
            DefinitiveListTactic::Vertical | DefinitiveListTactic::Mixed => {
                self.context.use_block_indent()
            }
            _ => false,
        };

        // Structural formatting: in an array, a blank line around each item on several lines, so
        // the items stand apart (decided): `[ BuiltIn { … }, <blank> BuiltIn { … } ]`.
        let blank = self.context.config.spaces_within_delimiters() && self.prefix == "[";
        let fmt = ListFormatting::new(self.nested_shape, self.context.config)
            .tactic(tactic)
            .trailing_separator(trailing_separator)
            .ends_with_newline(ends_with_newline)
            .blank_around_multiline(blank);

        write_list(&list_items, &fmt)
            .map(|items_str| (tactic == DefinitiveListTactic::Horizontal, items_str))
    }

    fn wrap_items(&self, items_str: &str, shape: Shape, is_extendable: bool) -> String {
        let shape = Shape {
            width: shape.width.saturating_sub(last_line_width(
                self.ident,
                self.context.config.tab_spaces(),
            )),
            ..shape
        };

        let (prefix, suffix) = match self.custom_delims {
            Some((lhs, rhs)) => (lhs, rhs),
            _ => (self.prefix, self.suffix),
        };

        let pad = if self.spaced { 1 } else { 0 };
        let extend_width = if items_str.is_empty() {
            2
        } else {
            first_line_width(items_str) + 1 + 2 * pad
        };
        let nested_indent_str = self
            .nested_shape
            .indent
            .to_string_with_newline(self.context.config);
        let indent_str = shape
            .block()
            .indent
            .to_string_with_newline(self.context.config);
        let mut result = String::with_capacity(
            self.ident.len() + items_str.len() + 2 + indent_str.len() + nested_indent_str.len(),
        );
        result.push_str(self.ident);
        result.push_str(prefix);
        let force_single_line = if self.context.config.style_edition() >= StyleEdition::Edition2024
        {
            !self.context.use_block_indent() || (is_extendable && extend_width <= shape.width)
        } else {
            // 2 = `()`
            let fits_one_line = items_str.len() + 2 + 2 * pad <= shape.width;
            !self.context.use_block_indent()
                || (self.context.inside_macro() && !items_str.contains('\n') && fits_one_line)
                || (is_extendable && extend_width <= shape.width)
        };
        // The chain argument marks only become blank lines in a vertical list.
        let spaced_chains = self.paren_next_line && !force_single_line;
        let unmarked;
        let items_str = if !spaced_chains && items_str.contains([CHAIN_ARG_START, CHAIN_ARG_END]) {
            unmarked = items_str.replace([CHAIN_ARG_START, CHAIN_ARG_END], "");
            unmarked.as_str()
        } else {
            items_str
        };
        if force_single_line {
            if self.spaced && !items_str.is_empty() {
                // A last item that overflows onto several lines (a closure, a block, a struct
                // literal) gets no space before the closing delimiter: `Ok( Self\n{ .. })`.
                result.push(' ');
                result.push_str(items_str);
                if !items_str.contains('\n') {
                    result.push(' ');
                }
            } else {
                result.push_str(items_str);
            }
        } else {
            if self.paren_next_line {
                // `name` / `(` / one argument per line / `)`.
                result.truncate(result.len() - prefix.len());
                result.push_str(&indent_str);
                result.push_str(prefix);
            }
            if !items_str.is_empty() {
                result.push_str(&nested_indent_str);
                if self.paren_next_line {
                    let aligned = align_commas(items_str, self.items.len());
                    result.push_str(&space_chain_args(&aligned));
                } else {
                    result.push_str(items_str);
                }
            }
            result.push_str(&indent_str);
        }
        result.push_str(suffix);
        result
    }

    fn rewrite(&self, shape: Shape) -> RewriteResult {
        let direct: Vec<Span> = if self.paren_next_line {
            self.items
                .iter()
                .filter_map(item_expr)
                .filter_map(direct_call)
                .collect()
        } else {
            Vec::new()
        };
        let pushed = direct.len();
        DIRECT_CALL_ARGS.with(|spans| spans.borrow_mut().extend(direct));
        let depth = CALL_DEPTH.with(|d| d.get()) + 1;
        let args: Vec<(Span, usize)> = if self.context.config.call_args_vertical() {
            self.items
                .iter()
                .filter_map(item_expr)
                .map(|e| (e.span, depth))
                .collect()
        } else {
            Vec::new()
        };
        let args_pushed = args.len();
        CALL_ARGS.with(|spans| spans.borrow_mut().extend(args));
        CALL_DEPTH.with(|d| d.set(depth));
        let rewritten = self.rewrite_items();
        CALL_DEPTH.with(|d| d.set(depth - 1));
        CALL_ARGS.with(|spans| {
            let mut spans = spans.borrow_mut();
            let len = spans.len();
            spans.truncate(len - args_pushed);
        });
        DIRECT_CALL_ARGS.with(|spans| {
            let mut spans = spans.borrow_mut();
            let len = spans.len();
            spans.truncate(len - pushed);
        });
        let (extendable, items_str) = rewritten?;

        // If we are using visual indent style and failed to format, retry with block indent.
        if !self.context.use_block_indent()
            && need_block_indent(&items_str, self.nested_shape)
            && !extendable
        {
            self.context.use_block.replace(true);
            let result = self.rewrite(shape);
            self.context.use_block.replace(false);
            return result;
        }

        Ok(self.wrap_items(&items_str, shape, extendable))
    }
}

/// Pads the arguments of a vertical call so their commas line up: `f    ,` / `name ,`. Only when
/// each argument is on one line of its own and there are no comments.
/// `align_commas` for the fields of a struct literal, where blank lines and comments on their own
/// lines may come between them: they end a group, and each group is aligned on its own (decided,
/// `Peer::new`). A field with a comment on its line leaves everything as it is.
pub(crate) fn align_commas_in_groups(items_str: &str) -> String {
    let lines: Vec<&str> = items_str.split('\n').collect();
    let separator = |l: &str| l.trim().is_empty() || l.trim_start().starts_with("//");
    let field = |l: &str| l.ends_with(',') && !l.contains("//") && !l.contains("/*");
    if !lines.iter().all(|l| separator(l) || field(l)) {
        return items_str.to_owned();
    }
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        if separator(lines[i]) {
            out.push(lines[i].to_owned());
            i += 1;
            continue;
        }
        let mut j = i;
        while j < lines.len() && !separator(lines[j]) {
            j += 1;
        }
        let group = lines[i..j].join("\n");
        let aligned = if j - i >= 2 {
            align_commas(&group, j - i)
        } else {
            group
        };
        out.extend(aligned.split('\n').map(str::to_owned));
        i = j;
    }
    out.join("\n")
}

pub(crate) fn align_commas(items_str: &str, count: usize) -> String {
    let lines: Vec<&str> = items_str.split('\n').collect();
    let simple = lines.len() == count
        && lines
            .iter()
            .all(|l| l.ends_with(',') && !l.contains("//") && !l.contains("/*"));
    if !simple {
        return items_str.to_owned();
    }
    let content: Vec<&str> = lines.iter().map(|l| &l[..l.len() - 1]).collect();
    let width = content
        .iter()
        .map(|c| c.trim_start().chars().count())
        .max()
        .unwrap_or(0);
    content
        .iter()
        .map(|c| {
            let pad = width - c.trim_start().chars().count();
            format!("{c}{} ,", " ".repeat(pad))
        })
        .join("\n")
}

fn need_block_indent(s: &str, shape: Shape) -> bool {
    s.lines().skip(1).any(|s| {
        s.find(|c| !char::is_whitespace(c))
            .map_or(false, |w| w + 1 < shape.indent.width())
    })
}

fn can_be_overflowed(context: &RewriteContext<'_>, items: &[OverflowableItem<'_>]) -> bool {
    items
        .last()
        .map_or(false, |x| x.can_be_overflowed(context, items.len()))
}

/// Returns a shape for the last argument which is going to be overflowed.
fn last_item_shape(
    lists: &[OverflowableItem<'_>],
    items: &[ListItem],
    shape: Shape,
    args_max_width: usize,
) -> Option<Shape> {
    if items.len() == 1 && !lists.get(0)?.is_nested_call() {
        return Some(shape);
    }
    let offset = items
        .iter()
        .dropping_back(1)
        .map(|i| {
            // 2 = ", "
            2 + i.inner_as_ref().len()
        })
        .sum();
    Shape {
        width: min(args_max_width, shape.width),
        ..shape
    }
    .offset_left_opt(offset)
}

fn shape_from_indent_style(
    context: &RewriteContext<'_>,
    shape: Shape,
    overhead: usize,
    offset: usize,
) -> Shape {
    let (shape, overhead) = if context.use_block_indent() {
        let shape = shape
            .block()
            .block_indent(context.config.tab_spaces())
            .with_max_width(context.config);
        (shape, 1) // 1 = ","
    } else {
        (shape.visual_indent(offset), overhead)
    };
    Shape {
        width: shape.width.saturating_sub(overhead),
        ..shape
    }
}

fn no_long_items(list: &[ListItem], short_array_element_width_threshold: usize) -> bool {
    list.iter()
        .all(|item| item.inner_as_ref().len() <= short_array_element_width_threshold)
}

/// In case special-case style is required, returns an offset from which we start horizontal layout.
pub(crate) fn maybe_get_args_offset(
    callee_str: &str,
    args: &[OverflowableItem<'_>],
    config: &Config,
) -> Option<(bool, usize)> {
    if let Some(&(_, num_args_before)) = args
        .get(0)?
        .special_cases(config)
        .find(|&&(s, _)| s == callee_str)
    {
        let all_simple = args.len() > num_args_before
            && is_every_expr_simple(&args[0..num_args_before])
            && is_every_expr_simple(&args[num_args_before + 1..]);

        Some((all_simple, num_args_before))
    } else {
        None
    }
}

// Structural formatting (fork only): `spaces_within_delimiters`.

/// Whether a delimited list gets spaces inside its delimiters, e.g. `foo( a, b )`. Also records
/// which nested argument lists inside it stay tight, e.g. `Add(10)` in `addr.call( Add(10) )`.
fn structural_spaced(
    context: &RewriteContext<'_>,
    prefix: &str,
    ident: &str,
    items: &[OverflowableItem<'_>],
) -> bool {
    if !context.config.spaces_within_delimiters() || items.is_empty() {
        return false;
    }
    match prefix {
        // A tuple of several items is tight, `let (a, b) =`, unless an item has delimiters of its
        // own: `( Box::new(trans), 64 )`.
        "(" if ident.trim().is_empty() && items.len() > 1 => {
            let mut tight = context.tight_delimited_args.borrow_mut();
            tight.extend(items.iter().filter_map(single_simple_arg));
            items.iter().any(|item| {
                context
                    .snippet_provider
                    .span_to_snippet(item.span())
                    .map_or(false, |s| s.contains(['(', '[', '{']))
            })
        }
        "(" => {
            // Attribute arguments: `derive( Debug, Clone )`, but a wrapper whose only argument is
            // itself a list stays tight, `doc(cfg( feature = "x" ))`, and so does a single
            // argument of at most 3 characters.
            if let [OverflowableItem::MetaItemInner(meta)] = items {
                // A nested list with one simple item, among other arguments, stays tight:
                // `cfg_attr( nightly, feature(doc_cfg) )`.
                if context.tight_delimited_args.borrow().contains(&meta.span()) {
                    return false;
                }
                let short = context
                    .snippet_provider
                    .span_to_snippet(meta.span())
                    .map_or(false, |s| s.chars().count() <= 3);
                let wrapper = matches!(
                    meta,
                    ast::MetaItemInner::MetaItem(ast::MetaItem {
                        kind: ast::MetaItemKind::List(..),
                        ..
                    })
                );
                return !short && !wrapper;
            }
            if items
                .iter()
                .any(|item| matches!(item, OverflowableItem::MetaItemInner(..)))
            {
                let mut tight = context.tight_delimited_args.borrow_mut();
                for item in items {
                    if let OverflowableItem::MetaItemInner(ast::MetaItemInner::MetaItem(
                        ast::MetaItem {
                            kind: ast::MetaItemKind::List(inner),
                            ..
                        },
                    )) = item
                    {
                        if let [only] = inner.as_slice() {
                            let simple = matches!(
                                only,
                                ast::MetaItemInner::Lit(..)
                                    | ast::MetaItemInner::MetaItem(ast::MetaItem {
                                        kind: ast::MetaItemKind::Word
                                            | ast::MetaItemKind::NameValue(..),
                                        ..
                                    })
                            );
                            if simple {
                                tight.insert(only.span());
                            }
                        }
                    }
                }
                return true;
            }
            // Generic parameters have their own rules.
            if items.iter().any(|item| {
                matches!(
                    item,
                    OverflowableItem::GenericParam(..) | OverflowableItem::PreciseCapturingArg(..)
                )
            }) {
                return false;
            }
            let mut tight = context.tight_delimited_args.borrow_mut();
            // A nested call is tight, whatever its arguments, so the nesting shows (decided):
            // `exec.block_on( increment(4, exec.clone()) )`. Only the outermost call is spaced.
            let mut lists = context.tight_lists.borrow_mut();
            let nested = lists.contains(&items[0].span().lo());
            // A short wrapper around a call is tight and the spaces go to the call inside, which
            // holds the content (decided): `Ok(Some( "x" ))`, `Ok(Some(Err( e )))`.
            let wrapper = !nested && is_wrapper(context, ident, items);
            if !wrapper {
                for item in items {
                    if let Some(arg) = single_simple_arg(item) {
                        tight.insert(arg);
                    }
                    mark_nested_calls(item, &mut lists);
                }
            }
            if nested || wrapper {
                return false;
            }
            if items.len() == 1 {
                let span = items[0].span();
                // A nested call with a single simple argument: `addr.call( Add(10) )`.
                if tight.contains(&span) {
                    return false;
                }
                // A single simple argument of at most 3 characters: `Err(e)`, `Ok(())`.
                let short = context
                    .snippet_provider
                    .span_to_snippet(span)
                    .map_or(false, |s| s.chars().count() <= 3);
                if short && is_simple_item(&items[0]) {
                    return false;
                }
            }
            true
        }
        "<" => {
            let mut tight = context.tight_delimited_args.borrow_mut();
            // Inside a spaced generic list, a generic list is tight, like nested parentheses
            // (decided): `NurseryStream< Result<Response<Wf>, PeerErr> >`.
            if items.iter().any(|item| tight.contains(&item.span())) {
                return false;
            }
            fn item_ty<'b>(item: &OverflowableItem<'b>) -> Option<&'b ast::Ty> {
                match item {
                    OverflowableItem::SegmentParam(SegmentParam::Type(ty)) => Some(ty),
                    OverflowableItem::SegmentParam(SegmentParam::Binding(constraint)) => {
                        match &constraint.kind {
                            ast::AssocItemConstraintKind::Equality {
                                term: ast::Term::Ty(ty),
                            } => Some(ty),
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }
            let spaced = items
                .iter()
                .any(|item| item_ty(item).is_some_and(is_generic_non_wrapper));
            if spaced {
                for ty in items.iter().filter_map(item_ty) {
                    let args = generic_type_args(ty).unwrap_or_default();
                    // Not around a qualified path, `Result< <M as Message>::Return, … >` (no
                    // `<<`), nor around a trait object, `Arc< dyn SpawnHandle<…> + Send >`.
                    let keep = args.iter().any(|a| {
                        matches!(
                            a.kind,
                            ast::TyKind::Path(Some(_), _)
                                | ast::TyKind::TraitObject(..)
                                | ast::TyKind::ImplTrait(..)
                        )
                    });
                    if !keep {
                        for arg in args {
                            tight.insert(arg.span);
                        }
                    }
                }
            }
            spaced
        }
        _ => false,
    }
}

/// The most characters of a wrapper and the call it wraps, names and `(` together, `Ok(Some(`.
const WRAPPER_MAX: usize = 11;

/// Whether a call of `ident` with `items` is a wrapper: its only argument is a call of a function
/// or macro (not a method) of the same kind, both functions or both macros, and both names with
/// their `(` take at most `WRAPPER_MAX` characters.
fn is_wrapper(context: &RewriteContext<'_>, ident: &str, items: &[OverflowableItem<'_>]) -> bool {
    let ident = ident.trim();
    if ident.is_empty() || ident.starts_with('.') {
        return false;
    }
    let expr = match items {
        [OverflowableItem::Expr(expr)] => *expr,
        [OverflowableItem::MacroArg(MacroArg::Expr(expr))] => &**expr,
        _ => return false,
    };
    let inner = match &expr.kind {
        ast::ExprKind::Call(func, args) if !args.is_empty() => {
            match context.snippet_provider.span_to_snippet(func.span) {
                Some(name) => name.to_owned(),
                None => return false,
            }
        }
        ast::ExprKind::MacCall(mac)
            if mac.args.delim == Delimiter::Parenthesis && !mac.args.tokens.is_empty() =>
        {
            format!("{}!", pprust_path(&mac.path))
        }
        _ => return false,
    };
    let simple = |n: &str| {
        n.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == ':' || c == '!')
    };
    // Not a macro around a call or the other way round (decided): `assert!( m("a", "b") )`.
    let same_kind = ident.ends_with('!') == inner.ends_with('!');
    same_kind && simple(ident) && simple(&inner) && ident.len() + inner.len() + 2 <= WRAPPER_MAX
}

fn pprust_path(path: &ast::Path) -> String {
    path.segments
        .iter()
        .map(|s| s.ident.as_str().to_owned())
        .collect::<Vec<_>>()
        .join("::")
}

/// Records the argument lists of the calls in the argument `item` as nested: through `&`, `*`, `!`,
/// `?`, `.await`, casts, fields and method chains, `&format!( … )`, `addr.call( … ).await`.
fn mark_nested_calls(item: &OverflowableItem<'_>, lists: &mut HashSet<rustc_span::BytePos>) {
    let expr = match item {
        OverflowableItem::Expr(expr) => *expr,
        OverflowableItem::MacroArg(MacroArg::Expr(expr)) => &**expr,
        _ => return,
    };
    let mut e = expr;
    loop {
        e = match &e.kind {
            ast::ExprKind::Call(_, args) => {
                if let Some(first) = args.first() {
                    lists.insert(first.span.lo());
                }
                return;
            }
            ast::ExprKind::MethodCall(call) => {
                if let Some(first) = call.args.first() {
                    lists.insert(first.span.lo());
                }
                &call.receiver
            }
            ast::ExprKind::MacCall(mac) => {
                if mac.args.delim == Delimiter::Parenthesis {
                    if let Some(first) = mac.args.tokens.iter().next() {
                        lists.insert(first.span().lo());
                    }
                }
                return;
            }
            ast::ExprKind::AddrOf(_, _, inner)
            | ast::ExprKind::Unary(_, inner)
            | ast::ExprKind::Try(inner)
            | ast::ExprKind::Await(inner, _)
            | ast::ExprKind::Cast(inner, _)
            | ast::ExprKind::Field(inner, _)
            | ast::ExprKind::Paren(inner) => inner,
            _ => return,
        };
    }
}

/// When `item` is itself a call, tuple struct or tuple struct pattern with a single simple
/// argument, the span of that argument.
fn single_simple_arg(item: &OverflowableItem<'_>) -> Option<Span> {
    let expr = match item {
        OverflowableItem::Expr(expr) => Some(*expr),
        OverflowableItem::MacroArg(MacroArg::Expr(expr)) => Some(&**expr),
        _ => None,
    };
    if let Some(expr) = expr {
        let args = match &expr.kind {
            ast::ExprKind::Call(_, args) => args,
            ast::ExprKind::MethodCall(call) => &call.args,
            _ => return None,
        };
        return match &args[..] {
            [arg] if is_structural_simple_expr(arg) => Some(arg.span),
            _ => None,
        };
    }
    let pat = match item {
        OverflowableItem::Pat(pat) => *pat,
        OverflowableItem::TuplePatField(TuplePatField::Pat(pat)) => *pat,
        OverflowableItem::MacroArg(MacroArg::Pat(pat)) => &**pat,
        _ => return None,
    };
    match &pat.kind {
        ast::PatKind::TupleStruct(_, _, pats) => match &pats[..] {
            [arg] if is_structural_simple_pat(arg) => Some(arg.span),
            _ => None,
        },
        _ => None,
    }
}

/// A list item that is an identifier, path, literal or `()`, as an expression or a pattern.
fn is_simple_item(item: &OverflowableItem<'_>) -> bool {
    match item {
        OverflowableItem::Expr(expr) => is_structural_simple_expr(expr),
        OverflowableItem::MacroArg(MacroArg::Expr(expr)) => is_structural_simple_expr(expr),
        OverflowableItem::Pat(pat) => is_structural_simple_pat(pat),
        OverflowableItem::TuplePatField(TuplePatField::Pat(pat)) => is_structural_simple_pat(pat),
        OverflowableItem::MacroArg(MacroArg::Pat(pat)) => is_structural_simple_pat(pat),
        _ => false,
    }
}

/// An identifier, path, literal or `()`.
fn is_structural_simple_expr(expr: &ast::Expr) -> bool {
    match &expr.kind {
        ast::ExprKind::Path(None, _) | ast::ExprKind::Lit(..) | ast::ExprKind::Underscore => true,
        ast::ExprKind::Tup(elems) => elems.is_empty(),
        _ => false,
    }
}

/// A binding without sub-pattern, `_`, `..`, a path, a literal or `()`.
fn is_structural_simple_pat(pat: &ast::Pat) -> bool {
    match &pat.kind {
        ast::PatKind::Ident(_, _, None)
        | ast::PatKind::Wild
        | ast::PatKind::Rest
        | ast::PatKind::Path(None, _) => true,
        ast::PatKind::Expr(expr) => is_structural_simple_expr(expr),
        ast::PatKind::Tuple(pats) => pats.is_empty(),
        _ => false,
    }
}

/// The type arguments of the last path segment of `ty`: `Event` in `Sender<Event>`.
fn generic_type_args(ty: &ast::Ty) -> Option<Vec<&ast::Ty>> {
    let ast::TyKind::Path(_, path) = &ty.kind else {
        return None;
    };
    let Some(ast::GenericArgs::AngleBracketed(args)) = path.segments.last()?.args.as_deref() else {
        return None;
    };
    Some(
        args.args
            .iter()
            .filter_map(|arg| match arg {
                ast::AngleBracketedArg::Arg(ast::GenericArg::Type(ty)) => Some(&**ty),
                ast::AngleBracketedArg::Constraint(ast::AssocItemConstraint {
                    kind:
                        ast::AssocItemConstraintKind::Equality {
                            term: ast::Term::Ty(ty),
                        },
                    ..
                }) => Some(&**ty),
                _ => None,
            })
            .collect(),
    )
}

/// The path of a trait bound with generic arguments, `Future<Output = ()>`, or of a closure trait
/// with arguments or a return type, `FnOnce() -> R`.
fn generic_bound(bound: &ast::GenericBound) -> Option<&ast::Path> {
    let ast::GenericBound::Trait(poly) = bound else {
        return None;
    };
    let path = &poly.trait_ref.path;
    let generic = match path.segments.last().and_then(|seg| seg.args.as_deref()) {
        Some(ast::GenericArgs::AngleBracketed(args)) => !args.args.is_empty(),
        Some(ast::GenericArgs::Parenthesized(args)) => {
            !args.inputs.is_empty() || matches!(args.output, ast::FnRetTy::Ty(..))
        }
        _ => false,
    };
    generic.then_some(path)
}

/// The type of a generic argument: `T` in `<T>` and in `<Item = T>`.
fn generic_arg_ty(arg: &ast::AngleBracketedArg) -> Option<&ast::Ty> {
    match arg {
        ast::AngleBracketedArg::Arg(ast::GenericArg::Type(ty)) => Some(ty),
        ast::AngleBracketedArg::Constraint(ast::AssocItemConstraint {
            kind:
                ast::AssocItemConstraintKind::Equality {
                    term: ast::Term::Ty(ty),
                },
            ..
        }) => Some(ty),
        _ => None,
    }
}

/// A type with generic arguments, or a qualified path like `<T as Trait>::Assoc`.
fn is_generic(ty: &ast::Ty) -> bool {
    match &ty.kind {
        // A trait object or `impl Trait` with a generic trait, `dyn Future<Output = ()> + Send`,
        // or a closure trait with more than `Fn()`: `dyn FnOnce() -> R`, `dyn Fn() + Send`.
        ast::TyKind::TraitObject(bounds, _) | ast::TyKind::ImplTrait(_, bounds) => {
            let closure = |b: &ast::GenericBound| {
                matches!(b, ast::GenericBound::Trait(poly) if poly.trait_ref.path.segments.last()
                    .and_then(|seg| seg.args.as_deref())
                    .is_some_and(|a| matches!(a, ast::GenericArgs::Parenthesized(..))))
            };
            bounds.iter().any(|b| generic_bound(b).is_some())
                || (bounds.len() > 1 && bounds.iter().any(closure))
        }
        ast::TyKind::Path(Some(_), _) => true,
        ast::TyKind::Path(None, path) => matches!(
            path.segments.last().and_then(|seg| seg.args.as_deref()),
            Some(ast::GenericArgs::AngleBracketed(args)) if !args.args.is_empty()
        ),
        _ => false,
    }
}

/// A generic type that is not just a wrapper. A wrapper has a single argument that is itself
/// generic, like `Option<Sender<Event>>`. The list around a non-wrapper gets spaces:
/// `Vec<Option< Sender<Event> >>`, `Poll< io::Result<usize> >`.
fn is_generic_non_wrapper(ty: &ast::Ty) -> bool {
    if !is_generic(ty) {
        return false;
    }
    // A trait object is a wrapper like a path, when it is only a trait with a single generic
    // argument: `dyn Relay<Box<X>>`. With more bounds it is not: `dyn Future<Output = X> + Send`.
    if let ast::TyKind::TraitObject(bounds, _) | ast::TyKind::ImplTrait(_, bounds) = &ty.kind {
        let wrapper = |path: &ast::Path| match path.segments.last().and_then(|s| s.args.as_deref())
        {
            Some(ast::GenericArgs::AngleBracketed(args)) => match &args.args[..] {
                [arg] => generic_arg_ty(arg).map_or(false, is_generic),
                _ => false,
            },
            _ => false,
        };
        return bounds.len() > 1 || bounds.iter().filter_map(generic_bound).any(|p| !wrapper(p));
    }
    let ast::TyKind::Path(None, path) = &ty.kind else {
        return true;
    };
    let arg_count = match path.segments.last().and_then(|seg| seg.args.as_deref()) {
        Some(ast::GenericArgs::AngleBracketed(args)) => args.args.len(),
        _ => 0,
    };
    match generic_type_args(ty).as_deref() {
        Some([inner]) if arg_count == 1 => !is_generic(inner),
        _ => true,
    }
}
