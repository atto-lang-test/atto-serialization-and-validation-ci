//! attoc-c: compile one `.atto` file to a C11 translation unit.
//!
//! usage: attoc-c [--emit=c | --emit=reference-wasm] <input.atto> [-o <output>]
//!
//! `--emit=reference-wasm` writes the shared frontend's guest Wasm for the same
//! source; the parity harness runs it as the reference result.
use std::io::Write;
use std::process::ExitCode;

#[cfg(feature = "native-session-v1")]
mod native_session;

mod machine_v1;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--machine-v1") {
        return machine_v1::run(&args);
    }

    if args.first().map(String::as_str) == Some("--native-session-v1") {
        #[cfg(feature = "native-session-v1")]
        if let Some(unit) = native_session::emit(&args[1..]) {
            return match std::io::stdout().lock().write_all(unit.as_bytes()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::from(2),
            };
        }
        eprintln!("E_NATIVE_DENIED_OR_INVALID");
        return ExitCode::FAILURE;
    }
    let mut wasm = false;
    if let Some(first) = args.first() {
        match first.as_str() {
            "--emit=c" => {
                args.remove(0);
            }
            "--emit=reference-wasm" => {
                wasm = true;
                args.remove(0);
            }
            "--version" => {
                println!(
                    "attoc-c {} (frontend atto-compiler-browser {})",
                    atto_c::EMITTER_VERSION,
                    atto_c::FRONTEND_VERSION
                );
                return ExitCode::SUCCESS;
            }
            _ => {}
        }
    }
    let (input, output) = match args.as_slice() {
        [input] => (input.as_str(), None),
        [input, flag, output] if flag == "-o" => (input.as_str(), Some(output.as_str())),
        _ => {
            eprintln!("usage: attoc-c [--emit=c | --emit=reference-wasm] <input.atto> [-o <output>]");
            return ExitCode::from(2);
        }
    };
    let source = match std::fs::read_to_string(input) {
        Ok(s) => s,
        Err(_) => {
            eprintln!("{input}: cannot read valid UTF-8 source");
            return ExitCode::from(2);
        }
    };
    let bytes = if wasm {
        atto_c::compile_reference_wasm(&source)
    } else {
        atto_c::compile_to_c(&source).map(String::into_bytes)
    };
    let bytes = match bytes {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{input}:{e}");
            return ExitCode::from(1);
        }
    };
    let written = match output {
        Some(path) => std::fs::write(path, &bytes),
        None => std::io::stdout().write_all(&bytes),
    };
    if written.is_err() {
        eprintln!("cannot write output");
        return ExitCode::from(2);
    }
    ExitCode::SUCCESS
}
