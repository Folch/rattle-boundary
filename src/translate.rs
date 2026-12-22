//! Classification of contract clauses: which ones can be evaluated at
//! runtime for concrete callers, and why the rest cannot.
//!
//! The v0 checked subset covers free functions whose parameters and
//! results are numbers, booleans, or slices, with clauses built from
//! integer arithmetic, comparisons, equality, and/or/imply, and
//! `length` over a slice parameter. Everything else is reported as
//! not checked with a reason. Nothing is skipped silently.
//!
//! Two documented readings:
//! - `≢` is read as inequality. At the boundary the values are
//!   concrete, so extensional inequality is what a caller can check.
//! - A slice parameter observed through `length` (with or without
//!   `.now`/`.old`) is bound to its length.

use std::collections::{HashMap, HashSet};

use crate::ast::{Clause, ClauseKind, Expr, Function, Item, Program};
use crate::parser::parse_clause_expr;

/// The kind of value an expression denotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Num,
    Bool,
    Slice,
    Tuple(Vec<Kind>),
    /// A type v0 does not understand, for example `Vec<u8>` or a
    /// project struct. Clauses using such a value are reported.
    Unknown,
}

/// Outcome of classifying one clause.
#[derive(Debug, Clone)]
pub enum ClauseCheck {
    /// The clause can be evaluated at runtime.
    Checked,
    /// The clause cannot be evaluated, with the reason.
    Unchecked { reason: String },
}

/// One clause with its parsing and classification outcome.
#[derive(Debug, Clone)]
pub struct ClauseStatus {
    pub clause: Clause,
    /// The structured expression, when the clause text parsed.
    pub expr: Option<Expr>,
    pub check: ClauseCheck,
}

/// One function with its classification outcome.
#[derive(Debug, Clone)]
pub struct FunctionStatus {
    pub func: Function,
    /// Whole-function skip reason, for example a `self` parameter.
    pub skip: Option<String>,
    pub clauses: Vec<ClauseStatus>,
}

impl FunctionStatus {
    /// True when at least one `requires` clause is checked.
    pub fn has_checked_requires(&self) -> bool {
        self.skip.is_none()
            && self.clauses.iter().any(|c| {
                c.clause.kind == ClauseKind::Requires && matches!(c.check, ClauseCheck::Checked)
            })
    }

    /// True when at least one `ensures` clause is checked.
    pub fn has_checked_ensures(&self) -> bool {
        !self.skip.is_some()
            && self.clauses.iter().any(|c| {
                c.clause.kind == ClauseKind::Ensures && matches!(c.check, ClauseCheck::Checked)
            })
    }
}

/// Classify every function in a parsed program.
pub fn classify(program: &Program) -> Vec<FunctionStatus> {
    program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(f) => Some(classify_function(f)),
            Item::Other { .. } => None,
        })
        .collect()
}

/// Classification context: what names mean inside clauses.
#[derive(Debug, Clone)]
pub struct Ctx {
    params: HashMap<String, Kind>,
    result: Option<Kind>,
    ghosts: HashSet<String>,
}

/// Build the classification context for a function, or None when the
/// function is skipped (bad name, self parameter, unsupported type).
/// The code generator uses this to emit checks.
pub fn ctx_for(f: &Function) -> Option<Ctx> {
    if !is_rust_ident(&f.name) || f.has_self {
        return None;
    }
    let mut params = HashMap::new();
    for p in &f.params {
        let kind = type_kind(&p.ty)?;
        params.insert(p.name.clone(), kind);
    }
    let result: Option<Kind> = f.ret.as_deref().map(ret_kind);
    let ghosts: HashSet<String> = f.ghost_params.iter().cloned().collect();
    Some(Ctx {
        params,
        result,
        ghosts,
    })
}

fn classify_function(f: &Function) -> FunctionStatus {
    // The generated function names must be valid Rust identifiers.
    if !is_rust_ident(&f.name) {
        return skipped(
            f,
            format!("name `{}` is not a valid Rust identifier", f.name),
        );
    }
    if f.has_self {
        return skipped(
            f,
            "methods with a self parameter are not supported in v0".to_string(),
        );
    }

    let mut params = HashMap::new();
    for p in &f.params {
        let Some(kind) = type_kind(&p.ty) else {
            return skipped(
                f,
                format!("parameter type `{}` is not supported in v0", p.ty),
            );
        };
        params.insert(p.name.clone(), kind);
    }

    // A return type we do not understand becomes Kind::Unknown, so
    // clauses that use `result` are reported as not checked instead of
    // crashing or silently passing.
    let result: Option<Kind> = f.ret.as_deref().map(ret_kind);

    let ghosts: HashSet<String> = f.ghost_params.iter().cloned().collect();
    let ctx = Ctx {
        params,
        result,
        ghosts,
    };

    let mut clauses = Vec::new();
    for clause in &f.clauses {
        clauses.push(classify_clause(clause, &ctx));
    }

    FunctionStatus {
        func: f.clone(),
        skip: None,
        clauses,
    }
}

fn classify_clause(clause: &Clause, ctx: &Ctx) -> ClauseStatus {
    if clause.kind == ClauseKind::Always {
        return ClauseStatus {
            clause: clause.clone(),
            expr: None,
            check: ClauseCheck::Unchecked {
                reason: "IO clauses are not checked in v0".to_string(),
            },
        };
    }
    let (expr, parse_err) = match parse_clause_expr(&clause.text) {
        Ok(e) => (Some(e), None),
        Err((msg, _)) => (None, Some(msg)),
    };
    let check = match (&expr, parse_err) {
        (Some(e), None) => match infer(e, ctx) {
            // A clause must be a proposition. A bare number is not.
            Ok(Kind::Bool) => ClauseCheck::Checked,
            Ok(k) => ClauseCheck::Unchecked {
                reason: format!("clause is a {k:?} value, not a proposition"),
            },
            Err(reason) => ClauseCheck::Unchecked { reason },
        },
        (_, Some(msg)) => ClauseCheck::Unchecked {
            reason: format!("clause expression could not be parsed: {msg}"),
        },
        _ => ClauseCheck::Unchecked {
            reason: "empty clause".to_string(),
        },
    };
    ClauseStatus {
        clause: clause.clone(),
        expr,
        check,
    }
}

fn skipped(f: &Function, reason: String) -> FunctionStatus {
    FunctionStatus {
        func: f.clone(),
        skip: Some(reason),
        clauses: f
            .clauses
            .iter()
            .map(|clause| ClauseStatus {
                clause: clause.clone(),
                expr: None,
                check: ClauseCheck::Unchecked {
                    reason: "function is skipped".to_string(),
                },
            })
            .collect(),
    }
}

/// Infer the kind of an expression, or explain why it has none in v0.
pub fn infer(e: &Expr, ctx: &Ctx) -> Result<Kind, String> {
    match e {
        Expr::Num(_) => Ok(Kind::Num),
        Expr::BoolLit(_) => Ok(Kind::Bool),
        Expr::Path(p) => infer_path(p, ctx),
        Expr::App { head, args } => {
            // The only builtin in v0 is `length` over a slice.
            if let Expr::Path(name) = head.as_ref() {
                if name == "length" {
                    if args.len() != 1 {
                        return Err(format!("length takes one argument, got {}", args.len()));
                    }
                    return match infer(&args[0], ctx)? {
                        Kind::Slice => Ok(Kind::Num),
                        other => Err(format!("length expects a slice, got {other:?}")),
                    };
                }
                return Err(format!("unknown function '{name}'"));
            }
            match head.as_ref() {
                Expr::List(_) => Err("list application is not checked in v0".to_string()),
                Expr::Lambda => Err("lambda application is not checked in v0".to_string()),
                _ => Err("cannot apply something that is not a name".to_string()),
            }
        }
        Expr::Bin { op, lhs, rhs } => {
            use crate::ast::BinOp;
            let lk = infer(lhs, ctx)?;
            let rk = infer(rhs, ctx)?;
            match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul => {
                    if lk == Kind::Num && rk == Kind::Num {
                        Ok(Kind::Num)
                    } else {
                        Err(format!("arithmetic needs numbers (got {lk:?} and {rk:?})"))
                    }
                }
                BinOp::Div | BinOp::Mod | BinOp::Pow => {
                    if *op == BinOp::Pow {
                        // Exponentiation is checked; division and
                        // remainder are not (v0).
                        if lk == Kind::Num && rk == Kind::Num {
                            Ok(Kind::Num)
                        } else {
                            Err(format!(
                                "exponentiation needs numbers (got {lk:?} and {rk:?})"
                            ))
                        }
                    } else {
                        Err("division and remainder are not checked in v0".to_string())
                    }
                }
                BinOp::Eq | BinOp::Ne => {
                    if lk == Kind::Slice && rk == Kind::Slice {
                        return Err("slice equality is not checked in v0".to_string());
                    }
                    if lk == rk && (lk == Kind::Num || lk == Kind::Bool) {
                        Ok(Kind::Bool)
                    } else {
                        Err(format!("cannot compare {lk:?} with {rk:?}"))
                    }
                }
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    if lk == Kind::Num && rk == Kind::Num {
                        Ok(Kind::Bool)
                    } else {
                        Err(format!("comparison needs numbers (got {lk:?} and {rk:?})"))
                    }
                }
                BinOp::And | BinOp::Or | BinOp::Imp => {
                    if lk == Kind::Bool && rk == Kind::Bool {
                        Ok(Kind::Bool)
                    } else {
                        Err(format!(
                            "boolean connective needs booleans (got {lk:?} and {rk:?})"
                        ))
                    }
                }
            }
        }
        Expr::Not(inner) => match infer(inner, ctx)? {
            Kind::Bool => Ok(Kind::Bool),
            other => Err(format!("not needs a boolean (got {other:?})")),
        },
        Expr::Group(inner) => infer(inner, ctx),
        Expr::List(_) => Err("list literals are not checked in v0".to_string()),
        Expr::Lambda => Err("lambda expressions are not checked in v0".to_string()),
        Expr::Unknown(s) => {
            if s.is_empty() {
                Err("empty clause fragment".to_string())
            } else {
                Err(format!("unparsed clause fragment {s:?}"))
            }
        }
    }
}

fn infer_path(p: &str, ctx: &Ctx) -> Result<Kind, String> {
    let segs: Vec<&str> = p.split('.').collect();
    if segs.len() == 1 {
        return match p {
            "true" | "false" => Ok(Kind::Bool),
            _ => {
                if let Some(k) = ctx.params.get(p) {
                    if *k == Kind::Slice {
                        Err("a slice parameter used directly as a value".to_string())
                    } else {
                        Ok(k.clone())
                    }
                } else if ctx.ghosts.contains(p) {
                    Err(format!("ghost parameter '{p}' is not checked"))
                } else if p == "result" {
                    match &ctx.result {
                        None => Err("function has no return value".to_string()),
                        Some(Kind::Unknown) => Err("result type not understood".to_string()),
                        Some(Kind::Tuple(_)) => {
                            Err("access a tuple result as result.0 or result.1".to_string())
                        }
                        Some(k) => Ok(k.clone()),
                    }
                } else {
                    Err(format!("unknown value '{p}'"))
                }
            }
        };
    }

    let head = segs[0];
    let fields = &segs[1..];
    // Slice parameters observed through .now/.old keep their kind.
    if let Some(Kind::Slice) = ctx.params.get(head) {
        if fields.len() == 1 && (fields[0] == "now" || fields[0] == "old") {
            return Ok(Kind::Slice);
        }
        return Err(format!(
            "field `.{}` is not supported on slice parameter `{head}`",
            fields.join("."),
        ));
    }
    // Tuple results observed through .0/.1.
    if head == "result" {
        if let Some(Kind::Tuple(kinds)) = &ctx.result {
            if fields.len() == 1 {
                if let Ok(idx) = fields[0].parse::<usize>() {
                    if let Some(k) = kinds.get(idx) {
                        if *k == Kind::Num || *k == Kind::Bool {
                            return Ok(k.clone());
                        }
                    }
                }
            }
            return Err("tuple result field is not understood".to_string());
        }
        return Err(format!("no fields on a scalar or unknown result (`{p}`)"));
    }
    if ctx.params.contains_key(head) {
        return Err(format!(
            "field access on parameter `{head}` is not supported"
        ));
    }
    Err(format!("unknown value '{head}'"))
}

/// Kind of a parameter type, or None when v0 does not support it.
pub fn type_kind(ty: &str) -> Option<Kind> {
    let t = ty.trim();
    if t == "bool" {
        return Some(Kind::Bool);
    }
    if is_numeric_type(t) {
        return Some(Kind::Num);
    }
    // Slices and arrays behind a reference: &[u8], &mut [u8], &[u8; N].
    if t.starts_with('&') && t.contains('[') {
        return Some(Kind::Slice);
    }
    None
}

/// Kind of a return type.
pub fn ret_kind(ret: &str) -> Kind {
    let t = ret.trim();
    if is_numeric_type(t) {
        return Kind::Num;
    }
    if t == "bool" {
        return Kind::Bool;
    }
    // Tuple types: split at top-level commas.
    if t.starts_with('(') && t.ends_with(')') {
        let inner = &t[1..t.len() - 1];
        let parts = split_top_level_commas(inner);
        if parts.len() >= 2 {
            let kinds: Vec<Kind> = parts.iter().map(|p| ret_kind(p)).collect();
            if kinds.iter().all(|k| *k == Kind::Num || *k == Kind::Bool) {
                return Kind::Tuple(kinds);
            }
        }
    }
    // Unknown return type: clauses using `result` will be reported.
    Kind::Unknown
}

pub fn is_numeric_type(t: &str) -> bool {
    matches!(
        t,
        "u8" | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
    )
}

pub fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match c {
            '<' | '[' | '(' => depth += 1,
            '>' | ']' | ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

fn is_rust_ident(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    fn first_function(src: &str) -> FunctionStatus {
        let program = parse("test.rt", src);
        classify(&program)
            .into_iter()
            .find(|s| s.func.name == "f")
            .expect("function f not found")
    }

    #[test]
    fn checks_slice_bounds_requires() {
        let s = first_function(
            r#"
pub fn f(s: &[u8], at: usize) -> u16
    requires { at + 2 ≤ length s.now }
{
    0
}
"#,
        );
        assert!(s.skip.is_none());
        assert!(matches!(s.clauses[0].check, ClauseCheck::Checked));
    }

    #[test]
    fn reports_spec_functions_as_unchecked() {
        let s = first_function(
            r#"
pub fn f(s: &[u8]) -> usize
    requires { specs.deflate_bound (length s.now) ≤ 10 }
{
    0
}
"#,
        );
        match &s.clauses[0].check {
            ClauseCheck::Unchecked { reason } => {
                assert!(
                    reason.contains("unknown function 'specs.deflate_bound'"),
                    "{reason}"
                );
            }
            _ => panic!("expected unchecked"),
        }
    }

    #[test]
    fn reads_ne_as_inequality() {
        let s = first_function(
            r#"
pub fn f(a: u64, b: u64) -> usize
    requires { a ≢ b }
    ensures few { result < 8 }
{
    0
}
"#,
        );
        assert!(matches!(s.clauses[0].check, ClauseCheck::Checked));
        assert!(matches!(s.clauses[1].check, ClauseCheck::Checked));
    }

    #[test]
    fn skips_self_methods() {
        let s = first_function(
            r#"
pub fn f(&self, x: u8) -> u8
    ensures { result ≡ self.now.room }
{
    x
}
"#,
        );
        assert!(s.skip.is_some());
        assert!(s.skip.unwrap().contains("self"));
    }

    #[test]
    fn reports_unsupported_param_types() {
        let s = first_function(
            r#"
pub fn f(data: Vec<u8>) -> usize { 0 }
"#,
        );
        assert!(s.skip.unwrap().contains("Vec<u8>"));
    }

    #[test]
    fn tuple_results_access_fields() {
        let s = first_function(
            r#"
pub fn f(n: u8) -> (u8, u8)
    ensures sum { result.0 + result.1 ≡ n }
{
    (0, 0)
}
"#,
        );
        assert!(matches!(s.clauses[0].check, ClauseCheck::Checked));
    }

    #[test]
    fn ghost_params_block_their_clauses() {
        let s = first_function(
            r#"
pub fn f(value: u8) -> u8
    ghost limit: { ℕ }
    requires { value < limit }
{
    value
}
"#,
        );
        match &s.clauses[0].check {
            ClauseCheck::Unchecked { reason } => {
                assert!(reason.contains("ghost parameter"), "{reason}");
            }
            _ => panic!("expected unchecked"),
        }
    }

    #[test]
    fn division_is_refused() {
        let s = first_function(
            r#"
pub fn f(a: u8, b: u8) -> u8
    requires { a / b < 10 }
{
    0
}
"#,
        );
        match &s.clauses[0].check {
            ClauseCheck::Unchecked { reason } => {
                assert!(reason.contains("division"), "{reason}");
            }
            _ => panic!("expected unchecked"),
        }
    }
}
