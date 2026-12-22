//! Integration tests: real contract fixtures in, generated Rust module
//! out, compiled with rustc, and executed. The demo binary asserts the
//! verdicts of the generated checks on concrete values, so a wrong
//! emission fails the suite.

use std::path::{Path, PathBuf};
use std::process::Command;

use rattle_boundary::{analyze, codegen};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn read_fixture(name: &str) -> String {
    std::fs::read_to_string(fixture(name)).expect("fixture readable")
}

fn find<'a>(
    functions: &'a [rattle_boundary::FunctionStatus],
    name: &str,
) -> &'a rattle_boundary::FunctionStatus {
    functions
        .iter()
        .find(|f| f.func.name == name)
        .unwrap_or_else(|| panic!("function {name} not found"))
}

fn clause_of<'a>(
    f: &'a rattle_boundary::FunctionStatus,
    kind: &str,
    name: Option<&str>,
) -> &'a rattle_boundary::translate::ClauseStatus {
    f.clauses
        .iter()
        .find(|c| c.clause.kind.as_str() == kind && c.clause.name.as_deref() == name)
        .unwrap_or_else(|| panic!("clause {kind} {name:?} not found"))
}

fn is_checked(c: &rattle_boundary::translate::ClauseStatus) -> bool {
    matches!(c.check, rattle_boundary::translate::ClauseCheck::Checked)
}

fn reason_of(c: &rattle_boundary::translate::ClauseStatus) -> String {
    match &c.check {
        rattle_boundary::translate::ClauseCheck::Unchecked { reason } => reason.clone(),
        rattle_boundary::translate::ClauseCheck::Checked => String::new(),
    }
}

#[test]
fn bytes_fixture_classifies_like_the_guide_says() {
    let a = analyze("bytes_excerpt.rt", &read_fixture("bytes_excerpt.rt"));
    assert!(
        a.program.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        a.program.diagnostics
    );

    // load16: bounds requires checked, spec ensures not.
    let load16 = find(&a.functions, "load16");
    assert!(load16.skip.is_none());
    assert!(is_checked(clause_of(load16, "requires", None)));
    assert!(!is_checked(clause_of(load16, "ensures", None)));
    assert!(
        reason_of(clause_of(load16, "ensures", None)).contains("unknown function 'specs.Loaded'")
    );

    // copy32: two named requires checked, spec ensures not.
    let copy32 = find(&a.functions, "copy32");
    assert!(is_checked(clause_of(copy32, "requires", Some("from"))));
    assert!(is_checked(clause_of(copy32, "requires", Some("to"))));
    assert!(!is_checked(clause_of(copy32, "ensures", None)));

    // put: cross-argument bounds checked.
    let put = find(&a.functions, "put");
    assert!(is_checked(clause_of(put, "requires", None)));

    // equal_bytes: the ≢ requires and the `few` ensures are checked.
    let equal_bytes = find(&a.functions, "equal_bytes");
    assert!(is_checked(clause_of(equal_bytes, "requires", None)));
    assert!(is_checked(clause_of(equal_bytes, "ensures", Some("few"))));
    assert!(!is_checked(clause_of(
        equal_bytes,
        "ensures",
        Some("equal")
    )));

    // match8: named requires a and b, ensures few checked.
    let match8 = find(&a.functions, "match8");
    assert!(is_checked(clause_of(match8, "requires", Some("a"))));
    assert!(is_checked(clause_of(match8, "requires", Some("b"))));
    assert!(is_checked(clause_of(match8, "ensures", Some("few"))));

    // extend_match: the `within` conjunction is checked.
    let extend = find(&a.functions, "extend_match");
    assert!(is_checked(clause_of(extend, "ensures", Some("within"))));
    assert!(!is_checked(clause_of(extend, "requires", Some("equal"))));
}

#[test]
fn blocks_fixture_skips_methods_and_reports_specs() {
    let a = analyze("blocks_excerpt.rt", &read_fixture("blocks_excerpt.rt"));

    // store: free function, spec functions not checked.
    let store = find(&a.functions, "store");
    assert!(store.skip.is_none());
    assert!(reason_of(clause_of(store, "requires", None))
        .contains("unknown function 'specs.deflate_bound'"));

    // room, literal_if, finish: self methods skipped.
    for name in ["room", "literal_if", "finish"] {
        let f = find(&a.functions, name);
        let reason = f.skip.clone().expect("method should be skipped");
        assert!(reason.contains("self"), "{name}: {reason}");
    }

    // new: associated function without self, but the result type is
    // not understood, so its clauses are reported.
    let new = find(&a.functions, "new");
    assert!(new.skip.is_none());
    assert!(new.func.in_impl);
    assert!(!is_checked(clause_of(new, "ensures", Some("kept"))));
}

#[test]
fn compress_fixture_handles_ghost_imports_and_io_clauses() {
    let a = analyze("compress_excerpt.rt", &read_fixture("compress_excerpt.rt"));

    // The ghost import is recorded and skipped.
    assert!(a
        .program
        .items
        .iter()
        .any(|i| matches!(i, rattle_boundary::ast::Item::Other { kind: "ghost", .. })));

    let main = find(&a.functions, "main");
    // always io clause: reported, not checked.
    let always = main
        .clauses
        .iter()
        .find(|c| c.clause.kind.as_str() == "always")
        .expect("always clause");
    assert!(reason_of(always).contains("IO clauses"));
    // ensures io: the Exits function is unknown.
    let ensures_io = clause_of(main, "ensures", Some("io"));
    assert!(reason_of(ensures_io).contains("unknown function 'Exits'"));

    // encode: spec ensures not checked.
    let encode = find(&a.functions, "encode");
    assert!(reason_of(clause_of(encode, "ensures", None))
        .contains("unknown function 'specs.Compresses'"));
}

#[test]
fn synthetic_fixture_covers_the_refusal_paths() {
    let a = analyze("synthetic.rt", &read_fixture("synthetic.rt"));

    // implication over checkable parts is checked.
    assert!(is_checked(clause_of(
        find(&a.functions, "imply_fn"),
        "requires",
        None
    )));

    // division refused.
    assert!(
        reason_of(clause_of(find(&a.functions, "div_fn"), "requires", None)).contains("division")
    );

    // list literal refused.
    assert!(reason_of(clause_of(find(&a.functions, "list_fn"), "requires", None)).contains("list"));

    // IO clause reported, the plain requires still checked.
    let io_fn = find(&a.functions, "io_fn");
    assert!(reason_of(
        io_fn
            .clauses
            .iter()
            .find(|c| c.clause.kind.as_str() == "always")
            .unwrap()
    )
    .contains("IO clauses"));
    assert!(is_checked(clause_of(io_fn, "requires", None)));

    // unknown value reported.
    assert!(reason_of(clause_of(
        find(&a.functions, "unknown_fn"),
        "requires",
        None
    ))
    .contains("unknown value 'ALL'"));

    // unsupported parameter type skips the whole function.
    let unsupported = find(&a.functions, "unsupported_fn");
    assert!(unsupported.skip.as_deref().unwrap().contains("Vec<u8>"));

    // self method skipped.
    assert!(find(&a.functions, "method_fn").skip.is_some());

    // tuple result: both clauses checked.
    let tuple_fn = find(&a.functions, "tuple_fn");
    assert!(is_checked(clause_of(tuple_fn, "requires", None)));
    assert!(is_checked(clause_of(tuple_fn, "ensures", Some("sum"))));
}

/// Generate the check module from the bytes fixture, compile it with
/// rustc, then compile and run a demo that asserts the verdicts.
#[test]
fn generated_module_compiles_and_the_checks_run() {
    let a = analyze("bytes_excerpt.rt", &read_fixture("bytes_excerpt.rt"));
    let module =
        codegen::generate(&[(a.file_name.clone(), a.functions.clone())], false).expect("generate");

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).to_path_buf();
    std::fs::create_dir_all(&dir).unwrap();
    let gen_path = dir.join("checks_generated.rs");
    std::fs::write(&gen_path, &module).unwrap();

    // 1. The module compiles standalone with a bare rustc call.
    let lib_out = dir.join("libchecks.rlib");
    let out = Command::new("rustc")
        .args(["--edition", "2021", "--crate-type", "lib", "-o"])
        .arg(&lib_out)
        .arg(&gen_path)
        .output()
        .expect("rustc available");
    assert!(
        out.status.success(),
        "rustc failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 2. A demo binary links the compiled module and asserts verdicts.
    let demo = dir.join("demo.rs");
    std::fs::write(
        &demo,
        r#"
fn main() {
    // load16 requires: at + 2 ≤ len(s)
    assert!(checks::check_load16(&[0u8; 5], 3).is_ok());
    assert!(checks::check_load16(&[0u8; 5], 4).is_err());

    // store16 requires: at + 2 ≤ len(s)
    assert!(checks::check_store16(&mut [0u8; 4], 2, 0).is_ok());
    assert!(checks::check_store16(&mut [0u8; 4], 3, 0).is_err());

    // copy32 requires: from + 32 ≤ len and to + 32 ≤ len
    assert!(checks::check_copy32(&mut [0u8; 64], 0, 32).is_ok());
    assert!(checks::check_copy32(&mut [0u8; 64], 40, 0).is_err());

    // put requires: at + len(source) ≤ len(target)
    assert!(checks::check_put(&mut [0u8; 8], 2, &[1u8, 2, 3]).is_ok());
    assert!(checks::check_put(&mut [0u8; 4], 3, &[1u8, 2]).is_err());

    // equal_bytes requires a ≠ b; ensures few: result < 8
    assert!(checks::check_equal_bytes(5, 6).is_ok());
    assert!(checks::check_equal_bytes(5, 5).is_err());
    assert!(checks::verify_equal_bytes(7, 5, 6).is_ok());
    assert!(checks::verify_equal_bytes(8, 5, 6).is_err());

    // match8 named requires; ensures few: result ≤ 8
    assert!(checks::check_match8(&[0u8; 16], 0, 8).is_ok());
    assert!(checks::check_match8(&[0u8; 16], 9, 0).is_err());
    assert!(checks::verify_match8(8, &[0u8; 16], 0, 8).is_ok());
    assert!(checks::verify_match8(9, &[0u8; 16], 0, 8).is_err());

    // extend_match ensures within: len ≤ result ≤ most
    assert!(checks::verify_extend_match(5, &[0u8; 16], 0, 8, 0, 8).is_ok());
    assert!(checks::verify_extend_match(9, &[0u8; 16], 0, 8, 0, 8).is_err());

    // The violation carries the contract text and the values.
    let err = checks::check_load16(&[0u8; 5], 4).unwrap_err();
    assert_eq!(err.function, "load16");
    assert_eq!(err.kind, "requires");
    assert_eq!(err.text, "at + 2 ≤ length s.now");
    assert!(err.detail.contains("at=4"), "detail: {}", err.detail);
    assert!(err.detail.contains("len(s)=5"), "detail: {}", err.detail);

    println!("ALL OK");
}
"#,
    )
    .unwrap();

    let demo_bin = dir.join("demo_bin");
    let out = Command::new("rustc")
        .args(["--edition", "2021", "--extern"])
        .arg(format!("checks={}", lib_out.display()))
        .args(["-o"])
        .arg(&demo_bin)
        .arg(&demo)
        .output()
        .expect("rustc available");
    assert!(
        out.status.success(),
        "demo compile failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let out = Command::new(&demo_bin).output().expect("demo runs");
    assert!(
        out.status.success(),
        "demo failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "ALL OK");
}

#[test]
fn cli_report_gen_and_json_work() {
    let bin = env!("CARGO_BIN_EXE_rattle-boundary");
    let bytes = fixture("bytes_excerpt.rt");

    // report: exact totals for the fixture.
    let out = Command::new(bin)
        .args(["report"])
        .arg(&bytes)
        .output()
        .expect("binary runs");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("7 functions, 22 clauses (14 checked, 8 not checked), 0 functions skipped"),
        "unexpected summary:\n{text}"
    );

    // parse --json: valid-looking JSON with statuses.
    let out = Command::new(bin)
        .args(["parse", "--json"])
        .arg(&bytes)
        .output()
        .expect("binary runs");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("\"status\": \"checked\""));
    assert!(text.contains("\"name\": \"load16\""));

    // gen --out: writes a module.
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).to_path_buf();
    let out_path = dir.join("cli_generated.rs");
    let _ = std::fs::remove_file(&out_path);
    let out = Command::new(bin)
        .args(["gen", "--out"])
        .arg(&out_path)
        .arg(&bytes)
        .output()
        .expect("binary runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let module = std::fs::read_to_string(&out_path).expect("module written");
    assert!(module.contains("pub fn check_load16"));

    // missing file: failure.
    let out = Command::new(bin)
        .args(["report", "/nonexistent/file.rt"])
        .output()
        .expect("binary runs");
    assert!(!out.status.success());
}
