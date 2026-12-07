//! Structural formatting (fork only): `one_line_simple_blocks`.
//!
//! A block other than a function body or a loop body goes on one line when it holds a single
//! simple statement: `if !closed { count += 1; }`, `else { break; }`. A statement is simple when
//! it has at most 3 parts, where each path, literal, call, method call, field access, operator,
//! `?`, `.await`, macro call, `return`, `break` and `continue` counts as one part.

use rustc_ast::ast;
use rustc_ast::token::TokenKind;
use rustc_ast::tokenstream::TokenTree;

use crate::expr::block_contains_comment;
use crate::macros::{MacroPosition, rewrite_macro};
use crate::rewrite::{Rewrite, RewriteContext};
use crate::shape::{Indent, Shape};
use crate::stmt::Stmt;

/// The maximum number of parts of a statement in a one-line block.
const MAX_PARTS: usize = 3;

/// Larger than any limit: the node is not simple.
const COMPLEX: usize = 100;

/// Whether the values of two `if` / `else` branches align: the same calls, with the same number of
/// arguments, down to the parts that differ. `Poll::Ready( Err(e) )` and `Poll::Ready( Ok(()) )`
/// align, `write!( f, "{}", a )` and `write!( f, "{} {}", a, b )` do not.
pub(crate) fn branches_align(a: &ast::Expr, b: &ast::Expr) -> bool {
    use ast::ExprKind::*;
    let calls =
        |e: &ast::Expr| matches!(e.kind, Call(..) | MethodCall(..) | MacCall(..) | Await(..));
    calls(a) && calls(b) && parts_align(a, b)
}

fn parts_align(a: &ast::Expr, b: &ast::Expr) -> bool {
    use ast::ExprKind::*;
    let all = |x: &[Box<ast::Expr>], y: &[Box<ast::Expr>]| {
        x.len() == y.len() && x.iter().zip(y).all(|(p, q)| parts_align(p, q))
    };
    match (&a.kind, &b.kind) {
        (Call(_, x), Call(_, y)) => all(x, y),
        (MethodCall(x), MethodCall(y)) => {
            x.seg.ident.name == y.seg.ident.name
                && parts_align(&x.receiver, &y.receiver)
                && all(&x.args, &y.args)
        }
        (Await(x, _), Await(y, _)) => parts_align(x, y),
        (MacCall(x), MacCall(y)) => {
            let args = |m: &ast::MacCall| {
                m.args
                    .tokens
                    .iter()
                    .filter(|t| matches!(t, TokenTree::Token(t, _) if t.kind == TokenKind::Comma))
                    .count()
            };
            let name = |m: &ast::MacCall| {
                m.path
                    .segments
                    .iter()
                    .map(|s| s.ident.name)
                    .collect::<Vec<_>>()
            };
            name(x) == name(y) && args(x) == args(y)
        }
        // A call against something else, or two other expressions: one column.
        (Call(..) | MethodCall(..) | MacCall(..) | Await(..), _)
        | (_, Call(..) | MethodCall(..) | MacCall(..) | Await(..)) => {
            !matches!((&a.kind, &b.kind), (MacCall(..), _) | (_, MacCall(..)))
        }
        _ => true,
    }
}

/// `{ stmt }` when `block` holds a single simple statement that fits in `shape`.
pub(crate) fn rewrite_one_line_block(
    context: &RewriteContext<'_>,
    block: &ast::Block,
    shape: Shape,
) -> Option<String> {
    if !context.config.one_line_simple_blocks()
        || (LINE_COMPONENTS.with(|c| c.get()) > MAX_LINE_COMPONENTS
            && !IN_ALIGN_GROUP.with(|c| c.get()))
        || block.rules != ast::BlockCheckMode::Default
        || block.stmts.len() != 1
        || block_contains_comment(context, block)
        || stmt_parts(&block.stmts[0]) > MAX_PARTS
    {
        return None;
    }
    // 4 = `{ ` and ` }`
    let stmt_shape = shape.offset_left_opt(2)?.sub_width_opt(2)?;
    let stmt = &block.stmts[0];
    let stmt_str = match &stmt.kind {
        // The visitor formats macro statements, `Stmt::rewrite` does not.
        ast::StmtKind::MacCall(mac) => {
            let semi = match mac.style {
                ast::MacStmtStyle::Semicolon => ";",
                ast::MacStmtStyle::NoBraces => "",
                ast::MacStmtStyle::Braces => return None,
            };
            let mac_shape = stmt_shape.sub_width_opt(semi.len())?;
            let mac_str =
                rewrite_macro(&mac.mac, context, mac_shape, MacroPosition::Statement).ok()?;
            format!("{mac_str}{semi}")
        }
        _ => Stmt::from_ast_node(stmt, true).rewrite(context, stmt_shape)?,
    };
    if stmt_str.contains('\n') {
        return None;
    }
    let result = format!("{{ {stmt_str} }}");
    (result.len() <= shape.width).then_some(result)
}

/// The number of parts of a statement, see the module documentation.
pub(crate) fn stmt_parts(stmt: &ast::Stmt) -> usize {
    match &stmt.kind {
        ast::StmtKind::Expr(expr) | ast::StmtKind::Semi(expr) => expr_parts(expr),
        ast::StmtKind::MacCall(mac) => mac_parts(&mac.mac),
        ast::StmtKind::Let(local) => match &local.kind {
            ast::LocalKind::Init(init) => 1 + expr_parts(init),
            _ => COMPLEX,
        },
        _ => COMPLEX,
    }
}

pub(crate) fn expr_parts(expr: &ast::Expr) -> usize {
    use ast::ExprKind::*;
    let sum = |exprs: &[Box<ast::Expr>]| exprs.iter().map(|e| expr_parts(e)).sum::<usize>();
    match &expr.kind {
        Path(..) | Lit(..) | Continue(..) | Underscore => 1,
        Paren(inner) => expr_parts(inner),
        Tup(elems) if elems.is_empty() => 1,
        Tup(elems) => 1 + sum(elems),
        Call(func, args) => 1 + expr_parts(func) + sum(args),
        MethodCall(call) => 1 + expr_parts(&call.receiver) + sum(&call.args),
        Field(inner, _)
        | Unary(_, inner)
        | Try(inner)
        | Await(inner, _)
        | AddrOf(_, _, inner)
        | Cast(inner, _) => 1 + expr_parts(inner),
        Binary(_, lhs, rhs) | Assign(lhs, rhs, _) | AssignOp(_, lhs, rhs) | Index(lhs, rhs, _) => {
            1 + expr_parts(lhs) + expr_parts(rhs)
        }
        Ret(value) | Break(_, value) => 1 + value.as_deref().map_or(0, expr_parts),
        MacCall(mac) => mac_parts(mac),
        _ => COMPLEX,
    }
}

/// A macro call counts 1, plus 1 for each of its comma separated arguments.
fn mac_parts(mac: &ast::MacCall) -> usize {
    let mut args = 0;
    let mut in_arg = false;
    for tree in mac.args.tokens.iter() {
        match tree {
            TokenTree::Token(token, _) if token.kind == TokenKind::Comma => in_arg = false,
            _ if !in_arg => {
                in_arg = true;
                args += 1;
            }
            _ => {}
        }
    }
    1 + args
}

/// Joins a prefix like `async move` or `move ||` with its block. Structural formatting
/// (`block_expr_brace_next_line`): a multi-line block starts on its own line, indented like its
/// closing brace.
pub(crate) fn join_block_prefix(
    context: &RewriteContext<'_>,
    prefix: &str,
    block_str: &str,
    indent: Indent,
) -> String {
    if context.config.block_expr_brace_next_line()
        && block_str.starts_with('{')
        && block_str.contains('\n')
    {
        format!(
            "{}{}{block_str}",
            prefix.trim_end(),
            indent.to_string_with_newline(context.config)
        )
    } else {
        format!("{prefix}{block_str}")
    }
}

/// Structural formatting (`struct_lit_brace_next_line`): a struct literal or pattern with this many
/// fields or more…
const SPLIT_MIN_FIELDS: usize = 2;
/// …and this many components or more goes one field per line.
const SPLIT_MIN_PARTS: usize = 6;

/// Whether a struct literal goes one field per line: a field counts 1 for its name plus the parts
/// of its value; a shorthand field counts 1. `ChatMsg { time: time as f64, sid, txt }` is 5, on
/// one line; `ChatMsgIn { sid: self.id, txt: msg.0 }` is 6, split.
pub(crate) fn struct_lit_split(fields: &[ast::ExprField], has_base_or_rest: bool) -> bool {
    let parts: usize = fields
        .iter()
        .map(|f| {
            if f.is_shorthand {
                1
            } else {
                1 + expr_parts(&f.expr)
            }
        })
        .sum::<usize>()
        + usize::from(has_base_or_rest);
    fields.len() + usize::from(has_base_or_rest) >= SPLIT_MIN_FIELDS && parts >= SPLIT_MIN_PARTS
}

/// `struct_lit_split` for a struct pattern.
pub(crate) fn struct_pat_split(fields: &[ast::PatField], rest: bool) -> bool {
    let parts: usize = fields
        .iter()
        .map(|f| {
            if f.is_shorthand {
                1
            } else {
                1 + pat_parts(&f.pat)
            }
        })
        .sum::<usize>()
        + usize::from(rest);
    fields.len() + usize::from(rest) >= SPLIT_MIN_FIELDS && parts >= SPLIT_MIN_PARTS
}

pub(crate) fn pat_parts(pat: &ast::Pat) -> usize {
    use ast::PatKind::*;
    let sum = |pats: &[ast::Pat]| pats.iter().map(pat_parts).sum::<usize>();
    match &pat.kind {
        Wild | Rest | Ident(_, _, None) | Path(..) | Expr(..) => 1,
        Ident(_, _, Some(sub)) => 1 + pat_parts(sub),
        Ref(inner, ..) | Deref(inner) | Paren(inner) => 1 + pat_parts(inner),
        TupleStruct(_, _, pats) => 1 + sum(pats),
        Tuple(pats) | Slice(pats) | Or(pats) => 1 + sum(pats),
        Struct(_, _, fields, _) => 1 + fields.len() * 2,
        _ => COMPLEX,
    }
}

/// Structural formatting: a line with more components than this has its chain split and its
/// blocks on several lines (decided).
pub(crate) const MAX_LINE_COMPONENTS: usize = 5;

thread_local! {
    /// The components of the statement being formatted.
    pub(crate) static LINE_COMPONENTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The line being formatted can align with its neighbours: a statement of a group
    /// (`blank_lines::ALIGN_GROUPS`) or a field of a struct literal. Alignment takes precedence
    /// over splitting for components (decided); the width limit still applies.
    pub(crate) static IN_ALIGN_GROUP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The components of an expression: each path segment, method, field, `.await`, macro name and
/// literal counts one, and `async` and closures one more than what they hold.
pub(crate) fn components(expr: &ast::Expr) -> usize {
    use ast::ExprKind::*;
    let sum = |exprs: &[Box<ast::Expr>]| exprs.iter().map(|e| components(e)).sum::<usize>();
    match &expr.kind {
        Path(_, path) => path.segments.len(),
        Lit(..) => 1,
        Paren(inner) | Unary(_, inner) | AddrOf(_, _, inner) | Try(inner) => components(inner),
        Cast(inner, _) | Field(inner, _) | Await(inner, _) => 1 + components(inner),
        Tup(elems) | Array(elems) => sum(elems),
        Call(func, args) => components(func) + sum(args),
        MethodCall(call) => 1 + components(&call.receiver) + sum(&call.args),
        Binary(_, lhs, rhs) | Assign(lhs, rhs, _) | AssignOp(_, lhs, rhs) | Index(lhs, rhs, _) => {
            components(lhs) + components(rhs)
        }
        Ret(value) | Break(_, value) => 1 + value.as_deref().map_or(0, components),
        MacCall(mac) => mac.path.segments.len() + token_components(&mac.args.tokens),
        Block(block, _) => block_components(block),
        Gen(_, block, ..) => 1 + block_components(block),
        Closure(closure) => 1 + components(&closure.body),
        Struct(lit) => {
            let fields: usize = lit.fields.iter().map(|f| 1 + components(&f.expr)).sum();
            lit.path.segments.len() + fields
        }
        _ => 1,
    }
}

fn block_components(block: &ast::Block) -> usize {
    block.stmts.iter().map(stmt_components).sum()
}

pub(crate) fn stmt_components(stmt: &ast::Stmt) -> usize {
    match &stmt.kind {
        ast::StmtKind::Let(local) => 1 + local.kind.init().map_or(0, components),
        ast::StmtKind::Expr(e) | ast::StmtKind::Semi(e) => components(e),
        ast::StmtKind::MacCall(m) => {
            m.mac.path.segments.len() + token_components(&m.mac.args.tokens)
        }
        _ => 1,
    }
}

/// The names and literals in the arguments of a macro.
fn token_components(tokens: &rustc_ast::tokenstream::TokenStream) -> usize {
    tokens
        .iter()
        .map(|tree| match tree {
            TokenTree::Token(token, _) => match token.kind {
                TokenKind::Ident(..) => 1,
                TokenKind::Literal(..) => 1,
                _ => 0,
            },
            TokenTree::Delimited(.., inner) => token_components(inner),
        })
        .sum()
}
