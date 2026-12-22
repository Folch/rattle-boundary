//! Human-readable reports: one line per clause, with the reason when
//! a clause is not checked.

use crate::ast::{Item, Program};
use crate::translate::{ClauseCheck, FunctionStatus};

/// One analyzed file, as the report and JSON need it.
pub struct Analysis {
    pub file_name: String,
    pub program: Program,
    pub functions: Vec<FunctionStatus>,
}

/// Render the full report for all analyzed files.
pub fn render(files: &[Analysis]) -> String {
    let mut out = String::new();
    let mut totals = Totals::default();
    for a in files {
        render_file(&mut out, a);
        for f in &a.functions {
            totals.functions += 1;
            if f.skip.is_some() {
                totals.skipped += 1;
            }
            for c in &f.clauses {
                totals.clauses += 1;
                match &c.check {
                    ClauseCheck::Checked => totals.checked += 1,
                    ClauseCheck::Unchecked { .. } => totals.unchecked += 1,
                }
            }
        }
    }
    out.push_str(&format!(
        "\nsummary: {} functions, {} clauses ({} checked, {} not checked), {} functions skipped\n",
        totals.functions, totals.clauses, totals.checked, totals.unchecked, totals.skipped
    ));
    out
}

fn render_file(out: &mut String, a: &Analysis) {
    out.push_str(&format!("== {} ==\n", a.file_name));
    for d in &a.program.diagnostics {
        out.push_str(&format!("  diagnostic line {}: {}\n", d.line, d.message));
    }
    for item in &a.program.items {
        if let Item::Other { kind, line } = item {
            out.push_str(&format!("  (skipped {kind} at line {line})\n"));
        }
    }
    for f in &a.functions {
        if let Some(reason) = &f.skip {
            out.push_str(&format!(
                "  {} (line {}): skipped ({reason})\n",
                f.func.name, f.func.line
            ));
            continue;
        }
        if f.clauses.is_empty() {
            continue;
        }
        out.push_str(&format!("  {} (line {})\n", f.func.name, f.func.line));
        for c in &f.clauses {
            let name = match &c.clause.name {
                Some(n) => format!(" {}", n),
                None => String::new(),
            };
            match &c.check {
                ClauseCheck::Checked => out.push_str(&format!(
                    "    {:<16} {}\n",
                    format!("{}{}", c.clause.kind.as_str(), name),
                    c.clause.text,
                )),
                ClauseCheck::Unchecked { reason } => out.push_str(&format!(
                    "    {:<16} {}  [not checked: {}]\n",
                    format!("{}{}", c.clause.kind.as_str(), name),
                    c.clause.text,
                    reason,
                )),
            }
        }
    }
    out.push('\n');
}

#[derive(Default)]
struct Totals {
    functions: usize,
    clauses: usize,
    checked: usize,
    unchecked: usize,
    skipped: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;
    use crate::translate::classify;

    #[test]
    fn renders_checked_and_unchecked_lines() {
        let src = r#"
pub fn load16(s: &[u8], at: usize) -> u16
    requires { at + 2 ≤ length s.now }
    ensures { specs.Loaded 2 result (drop at s.now) }
{
    0
}
"#;
        let program = parse("test.rt", src);
        let functions = classify(&program);
        let report = render(&[Analysis {
            file_name: "test.rt".to_string(),
            program,
            functions,
        }]);
        assert!(report.contains("requires"), "{report}");
        assert!(report.contains("at + 2 ≤ length s.now"), "{report}");
        assert!(
            report.contains("not checked: unknown function 'specs.Loaded'"),
            "{report}"
        );
        assert!(report.contains("1 checked, 1 not checked"), "{report}");
    }
}
