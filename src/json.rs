//! JSON output for `parse --json`, hand-rolled to keep the tool
//! dependency-free.

use crate::ast::Item;
use crate::report::Analysis;
use crate::translate::{ClauseCheck, FunctionStatus};

/// Serialize all analyzed files as one JSON document.
pub fn to_json(files: &[Analysis]) -> String {
    let mut out = String::from("{\n  \"files\": [\n");
    for (i, a) in files.iter().enumerate() {
        out.push_str(&format!(
            "    {{\n      \"file\": {},\n",
            json_str(&a.file_name)
        ));
        out.push_str("      \"diagnostics\": [");
        let mut first = true;
        for d in &a.program.diagnostics {
            if !first {
                out.push(',');
            }
            first = false;
            out.push_str(&format!(
                "\n        {{\"line\": {}, \"message\": {}}}",
                d.line,
                json_str(&d.message)
            ));
        }
        out.push_str("],\n");

        out.push_str("      \"others\": [");
        first = true;
        for item in &a.program.items {
            if let Item::Other { kind, line } = item {
                if !first {
                    out.push(',');
                }
                first = false;
                out.push_str(&format!(
                    "\n        {{\"kind\": {}, \"line\": {}}}",
                    json_str(kind),
                    line
                ));
            }
        }
        out.push_str("],\n");

        out.push_str("      \"functions\": [\n");
        for (j, f) in a.functions.iter().enumerate() {
            out.push_str(&function_json(f));
            if j + 1 < a.functions.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str("      ]\n    }");
        if i + 1 < files.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n}\n");
    out
}

fn function_json(f: &FunctionStatus) -> String {
    let func = &f.func;
    let mut s = String::from("        {\n");
    s.push_str(&format!("          \"name\": {},\n", json_str(&func.name)));
    s.push_str(&format!("          \"pub\": {},\n", func.is_pub));
    s.push_str(&format!("          \"line\": {},\n", func.line));
    s.push_str(&format!("          \"inImpl\": {},\n", func.in_impl));
    s.push_str(&format!("          \"hasSelf\": {},\n", func.has_self));
    s.push_str(&format!(
        "          \"skip\": {},\n",
        match &f.skip {
            Some(r) => json_str(r),
            None => "null".to_string(),
        }
    ));
    s.push_str("          \"params\": [");
    for (i, p) in func.params.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            "\n            {{\"name\": {}, \"type\": {}}}",
            json_str(&p.name),
            json_str(&p.ty)
        ));
    }
    s.push_str("],\n");
    s.push_str(&format!(
        "          \"ret\": {},\n",
        match &func.ret {
            Some(r) => json_str(r),
            None => "null".to_string(),
        }
    ));
    s.push_str("          \"clauses\": [\n");
    for (i, c) in f.clauses.iter().enumerate() {
        s.push_str(&clause_json(c));
        if i + 1 < f.clauses.len() {
            s.push(',');
        }
        s.push('\n');
    }
    s.push_str("          ]\n        }");
    s
}

fn clause_json(c: &crate::translate::ClauseStatus) -> String {
    let clause = &c.clause;
    let (status, reason): (&str, String) = match &c.check {
        ClauseCheck::Checked => ("\"checked\"", "null".to_string()),
        ClauseCheck::Unchecked { reason } => ("\"unchecked\"", json_str(reason)),
    };
    format!(
        "            {{\n              \"kind\": {},\n              \"name\": {},\n              \"line\": {},\n              \"text\": {},\n              \"status\": {},\n              \"reason\": {}\n            }}",
        json_str(clause.kind.as_str()),
        match &clause.name {
            Some(n) => json_str(n),
            None => "null".to_string(),
        },
        clause.line,
        json_str(&clause.text),
        status,
        reason,
    )
}

/// Quote a string as JSON. Unicode stays as-is; control characters
/// are escaped.
fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;
    use crate::translate::classify;

    #[test]
    fn produces_json_with_statuses() {
        let src = r#"
pub fn load16(s: &[u8], at: usize) -> u16
    requires { at + 2 ≤ length s.now }
{
    0
}
"#;
        let program = parse("test.rt", src);
        let functions = classify(&program);
        let json = to_json(&[Analysis {
            file_name: "test.rt".to_string(),
            program,
            functions,
        }]);
        assert!(json.contains("\"status\": \"checked\""), "{json}");
        assert!(json.contains("\"name\": \"load16\""), "{json}");
        // Unicode clause text survives as-is.
        assert!(json.contains("at + 2 ≤ length s.now"), "{json}");
    }

    #[test]
    fn escapes_quotes_in_clause_text() {
        let s = json_str("say \"hi\"");
        assert_eq!(s, "\"say \\\"hi\\\"\"");
    }
}
