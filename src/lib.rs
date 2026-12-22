//! rattle-boundary turns Rattle contracts into runtime checks for the
//! Rust side of the boundary.
//!
//! Rattle proves that a function meets its `requires` and `ensures`
//! clauses for callers that prove them. A Rust caller cannot prove
//! anything, and upstream checks nothing at run time. This crate reads
//! the contracts out of `.rt` source, reports which clauses can be
//! evaluated for concrete values, and generates a self-contained Rust
//! module with the checks.
//!
//! # Pipeline
//!
//! ```text
//! .rt source -> parse -> classify -> generate / report / json
//! ```
//!
//! [`analyze`] runs the first two steps for one file; [`codegen`],
//! [`report`] and [`json`] render the result.

pub mod ast;
pub mod codegen;
pub mod evaluate;
pub mod json;
pub mod lexer;
pub mod parser;
pub mod report;
pub mod translate;

pub use report::Analysis;
pub use translate::{ClauseCheck, FunctionStatus};

/// Parse one source file and classify every function in it.
pub fn analyze(file_name: &str, source: &str) -> Analysis {
    let program = parser::parse(file_name, source);
    let functions = translate::classify(&program);
    Analysis {
        file_name: file_name.to_string(),
        program,
        functions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_to_end_on_a_real_shape_clause() {
        // Shape copied from rattle/examples/zlib/bytes/src/lib.rt
        let src = r#"
pub fn load16(s: &[u8], at: usize) -> u16
    requires { at + 2 ≤ length s.now }
    ensures { specs.Loaded 2 result (drop at s.now) }
{
    0
}
"#;
        let a = analyze("bytes.rt", src);
        assert_eq!(a.functions.len(), 1);
        let f = &a.functions[0];
        assert!(f.has_checked_requires());
        assert!(!f.has_checked_ensures());

        let module = codegen::generate(&[(a.file_name.clone(), vec![f.clone()])], false).unwrap();
        assert!(module.contains("pub fn check_load16"));
        assert!(module.contains("not checked (unknown function 'specs.Loaded')"));

        // The reference evaluator agrees with the emitted check.
        let requires = &f.clauses[0];
        let expr = requires.expr.as_ref().unwrap();
        let mut env = evaluate::Env::new();
        env.int("at", 3);
        env.int("s", 5); // a slice parameter is bound to its length
        assert_eq!(evaluate::eval(expr, &env), Ok(evaluate::Val::Bool(true)));
        env.int("at", 4);
        assert_eq!(evaluate::eval(expr, &env), Ok(evaluate::Val::Bool(false)));
    }
}
