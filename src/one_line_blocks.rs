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

/// `{ stmt }` when `block` holds a single simple statement that fits in `shape`.
pub(crate) fn rewrite_one_line_block(
    context: &RewriteContext<'_>,
    block: &ast::Block,
    shape: Shape,
) -> Option<String> {
    if !context.config.one_line_simple_blocks()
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
