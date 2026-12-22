//! Command-line interface for rattle-boundary.
//!
//! ```text
//! rattle-boundary parse [--json] <files...>   show contracts and status
//! rattle-boundary gen --out <file.rs> <files...>   emit a check module
//! rattle-boundary report <files...>           summary of what is checked
//! ```

use std::process::ExitCode;

use rattle_boundary::{codegen, json, report, Analysis};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("rattle-boundary: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(command) = args.first() else {
        return Err(usage());
    };
    match command.as_str() {
        "parse" => cmd_parse(args),
        "gen" => cmd_gen(args),
        "report" => cmd_report(args),
        "-h" | "--help" | "help" => {
            println!("{}", usage());
            Ok(())
        }
        other => Err(format!("unknown command `{other}`\n\n{}", usage())),
    }
}

fn usage() -> String {
    "usage:\n  \
     rattle-boundary parse [--json] <files...>   show contracts and status\n  \
     rattle-boundary gen [--module] --out <file.rs> <files...>   emit a check module\n  \
     rattle-boundary report <files...>           summary of what is checked"
        .to_string()
}

/// Split arguments into flags and file names for a command.
struct CmdArgs {
    files: Vec<String>,
    json: bool,
    out: Option<String>,
    module: bool,
}

fn parse_cmd_args(args: &[String], allow_json: bool, allow_out: bool) -> Result<CmdArgs, String> {
    let mut out = CmdArgs {
        files: Vec::new(),
        json: false,
        out: None,
        module: false,
    };
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--json" if allow_json => out.json = true,
            "--module" if allow_out => out.module = true,
            "--out" if allow_out => {
                i += 1;
                out.out = Some(
                    args.get(i)
                        .ok_or_else(|| "`--out` needs a file name".to_string())?
                        .clone(),
                );
            }
            other if other.starts_with('-') => return Err(format!("unknown option `{other}`")),
            _ => out.files.push(args[i].clone()),
        }
        i += 1;
    }
    if out.files.is_empty() {
        return Err("no input files".to_string());
    }
    Ok(out)
}

fn analyze_all(files: &[String]) -> Result<Vec<Analysis>, String> {
    let mut analyses = Vec::new();
    for file in files {
        let source =
            std::fs::read_to_string(file).map_err(|e| format!("cannot read {file}: {e}"))?;
        analyses.push(rattle_boundary::analyze(file, &source));
    }
    Ok(analyses)
}

fn print_diagnostics(analyses: &[Analysis]) {
    for a in analyses {
        for d in &a.program.diagnostics {
            eprintln!("{}:{}: warning: {}", a.file_name, d.line, d.message);
        }
    }
}

fn cmd_parse(args: &[String]) -> Result<(), String> {
    let cmd = parse_cmd_args(args, true, false)?;
    let analyses = analyze_all(&cmd.files)?;
    print_diagnostics(&analyses);
    if cmd.json {
        print!("{}", json::to_json(&analyses));
    } else {
        print!("{}", report::render(&analyses));
    }
    Ok(())
}

fn cmd_report(args: &[String]) -> Result<(), String> {
    let cmd = parse_cmd_args(args, false, false)?;
    let analyses = analyze_all(&cmd.files)?;
    print_diagnostics(&analyses);
    print!("{}", report::render(&analyses));
    Ok(())
}

fn cmd_gen(args: &[String]) -> Result<(), String> {
    let cmd = parse_cmd_args(args, false, true)?;
    let analyses = analyze_all(&cmd.files)?;
    print_diagnostics(&analyses);
    let pairs: Vec<(String, Vec<rattle_boundary::FunctionStatus>)> = analyses
        .iter()
        .map(|a| (a.file_name.clone(), a.functions.clone()))
        .collect();
    let module = codegen::generate(&pairs, cmd.module).map_err(|errors| errors.join("\n"))?;
    match &cmd.out {
        Some(path) => {
            std::fs::write(path, &module).map_err(|e| format!("cannot write {path}: {e}"))?;
            eprintln!("wrote {}", path);
        }
        None => print!("{module}"),
    }
    Ok(())
}
