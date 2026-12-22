//! Reference evaluator for checkable clauses.
//!
//! Evaluates the same expression subset the code generator emits, over
//! concrete integer and boolean values. Slice parameters are bound to
//! their length, because every v0 check only observes lengths. The
//! evaluator is the reference implementation used by the tests to
//! cross-check the generated code, and it never panics: anything it
//! cannot evaluate is an error.

use std::collections::HashMap;

use crate::ast::{BinOp, Expr};

/// A concrete value an expression can take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Val {
    Int(i128),
    Bool(bool),
}

/// Concrete bindings for the names a clause can mention.
#[derive(Debug, Clone, Default)]
pub struct Env {
    values: HashMap<String, Val>,
}

impl Env {
    pub fn new() -> Env {
        Env::default()
    }

    /// Bind an integer-valued name.
    pub fn int(&mut self, name: &str, v: i128) -> &mut Env {
        self.values.insert(name.to_string(), Val::Int(v));
        self
    }

    /// Bind a boolean-valued name.
    pub fn boolean(&mut self, name: &str, v: bool) -> &mut Env {
        self.values.insert(name.to_string(), Val::Bool(v));
        self
    }
}

/// Evaluate an expression, or explain why it cannot be evaluated.
pub fn eval(e: &Expr, env: &Env) -> Result<Val, String> {
    match e {
        Expr::Num(n) => Ok(Val::Int(*n)),
        Expr::BoolLit(b) => Ok(Val::Bool(*b)),
        Expr::Path(p) => eval_path(p, env),
        Expr::App { head, args } => {
            if let Expr::Path(name) = head.as_ref() {
                if name == "length" {
                    if args.len() != 1 {
                        return Err(format!("length takes one argument, got {}", args.len()));
                    }
                    // Slice parameters are bound to their length, so
                    // length of a slice (with or without .now/.old) is
                    // the bound value itself.
                    return eval(&args[0], env);
                }
                return Err(format!("unknown function '{name}'"));
            }
            Err("cannot apply something that is not a name".to_string())
        }
        Expr::Bin { op, lhs, rhs } => {
            let l = eval(lhs, env)?;
            let r = eval(rhs, env)?;
            eval_bin(*op, l, r)
        }
        Expr::Not(inner) => match eval(inner, env)? {
            Val::Bool(b) => Ok(Val::Bool(!b)),
            _ => Err("not needs a boolean".to_string()),
        },
        Expr::Group(inner) => eval(inner, env),
        Expr::List(_) => Err("list literals are not evaluated".to_string()),
        Expr::Lambda => Err("lambda expressions are not evaluated".to_string()),
        Expr::Unknown(s) => Err(format!("unparsed clause fragment {s:?}")),
    }
}

fn eval_path(p: &str, env: &Env) -> Result<Val, String> {
    // Dotted paths: slice parameters observed through .now/.old map
    // to the bound length; anything else is not evaluable.
    let base = match p.split_once('.') {
        Some((head, fields)) => {
            if fields == "now" || fields == "old" {
                head
            } else {
                return Err(format!("field access on `{p}` is not evaluated"));
            }
        }
        None => p,
    };
    env.values
        .get(base)
        .copied()
        .ok_or_else(|| format!("unbound name '{p}'"))
}

fn eval_bin(op: BinOp, l: Val, r: Val) -> Result<Val, String> {
    match (op, l, r) {
        (BinOp::Add, Val::Int(a), Val::Int(b)) => Ok(Val::Int(a.wrapping_add(b))),
        (BinOp::Sub, Val::Int(a), Val::Int(b)) => Ok(Val::Int(a.wrapping_sub(b))),
        (BinOp::Mul, Val::Int(a), Val::Int(b)) => Ok(Val::Int(a.wrapping_mul(b))),
        (BinOp::Pow, Val::Int(a), Val::Int(b)) => {
            if b < 0 {
                return Err("negative exponent is not evaluated".to_string());
            }
            Ok(Val::Int(a.wrapping_pow(b as u32)))
        }
        (BinOp::Div, _, _) | (BinOp::Mod, _, _) => {
            Err("division and remainder are not evaluated".to_string())
        }
        (BinOp::Eq, Val::Int(a), Val::Int(b)) => Ok(Val::Bool(a == b)),
        (BinOp::Eq, Val::Bool(a), Val::Bool(b)) => Ok(Val::Bool(a == b)),
        (BinOp::Ne, Val::Int(a), Val::Int(b)) => Ok(Val::Bool(a != b)),
        (BinOp::Ne, Val::Bool(a), Val::Bool(b)) => Ok(Val::Bool(a != b)),
        (BinOp::Lt, Val::Int(a), Val::Int(b)) => Ok(Val::Bool(a < b)),
        (BinOp::Le, Val::Int(a), Val::Int(b)) => Ok(Val::Bool(a <= b)),
        (BinOp::Gt, Val::Int(a), Val::Int(b)) => Ok(Val::Bool(a > b)),
        (BinOp::Ge, Val::Int(a), Val::Int(b)) => Ok(Val::Bool(a >= b)),
        (BinOp::And, Val::Bool(a), Val::Bool(b)) => Ok(Val::Bool(a && b)),
        (BinOp::Or, Val::Bool(a), Val::Bool(b)) => Ok(Val::Bool(a || b)),
        (BinOp::Imp, Val::Bool(a), Val::Bool(b)) => Ok(Val::Bool(!a || b)),
        (op, a, b) => Err(format!(
            "operator {} does not apply to {:?} and {:?}",
            op.symbol(),
            a,
            b
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_clause_expr;

    fn eval_text(text: &str, env: &Env) -> Result<Val, String> {
        let expr = parse_clause_expr(text).expect("clause should parse");
        eval(&expr, env)
    }

    #[test]
    fn evaluates_slice_bounds() {
        let mut env = Env::new();
        env.int("at", 3);
        env.int("s", 5); // a slice parameter is bound to its length
        assert_eq!(
            eval_text("at + 2 ≤ length s.now", &env),
            Ok(Val::Bool(true))
        );
        env.int("at", 4);
        assert_eq!(
            eval_text("at + 2 ≤ length s.now", &env),
            Ok(Val::Bool(false))
        );
    }

    #[test]
    fn evaluates_inequality_reading_of_ne() {
        let mut env = Env::new();
        env.int("a", 5);
        env.int("b", 6);
        assert_eq!(eval_text("a ≢ b", &env), Ok(Val::Bool(true)));
        env.int("b", 5);
        assert_eq!(eval_text("a ≢ b", &env), Ok(Val::Bool(false)));
    }

    #[test]
    fn evaluates_conjunction_and_implication() {
        let mut env = Env::new();
        env.int("len", 2);
        env.int("result", 3);
        env.int("most", 4);
        assert_eq!(
            eval_text("len ≤ result × result ≤ most", &env),
            Ok(Val::Bool(true))
        );
        env.int("result", 5);
        assert_eq!(
            eval_text("len ≤ result × result ≤ most", &env),
            Ok(Val::Bool(false))
        );
        // implication: false antecedent makes it true
        env.boolean("p", false);
        env.boolean("q", false);
        assert_eq!(eval_text("p → q", &env), Ok(Val::Bool(true)));
        env.boolean("p", true);
        assert_eq!(eval_text("p → q", &env), Ok(Val::Bool(false)));
    }

    #[test]
    fn evaluates_exponentiation() {
        let mut env = Env::new();
        env.int("a", u32::MAX as i128);
        env.int("b", 1);
        // a + b < 2 ^ 32 fails for u32::MAX + 1
        assert_eq!(eval_text("a + b < 2 ^ 32", &env), Ok(Val::Bool(false)));
        env.int("b", 0);
        assert_eq!(eval_text("a + b < 2 ^ 32", &env), Ok(Val::Bool(true)));
        // 2 ^ 32 = 4294967296 exactly
        assert_eq!(
            eval_text("2 ^ 32 ≡ 4294967296", &Env::new()),
            Ok(Val::Bool(true))
        );
    }

    #[test]
    fn refuses_unsupported_operands() {
        let mut env = Env::new();
        env.int("a", 6);
        env.int("b", 3);
        assert!(eval_text("a / b < 2", &env).is_err());
        assert!(eval_text("specs.Loaded 2 result", &env).is_err());
    }
}
