//! Check Rust code for constant-time behavior.

#![forbid(unsafe_code)]

mod generate;

use std::{env, io, process};

const HELP: &str = "\
Check Rust code for constant-time behavior

Usage: cargo ctverify [COMMAND]

Without a command, run the backends listed in `default` in ctverify/config.toml.

Commands:
  run        Verify drivers with cargo-checkct and BINSEC
  wasmcop    Sample a WebAssembly driver with Wasmcop (experimental)
  callgrind  Compare host instruction counts with Callgrind (experimental)
  init       Create a persistent cargo-checkct workspace
  add        Add a driver to a persistent workspace
  help       Print this message or help for a command

Options:
  -h, --help     Print help
  -V, --version  Print version";

fn main() {
    process::exit(run().unwrap_or_else(|err| {
        eprintln!("error: {err}");
        1
    }));
}

fn run() -> io::Result<i32> {
    let mut args = env::args_os().skip(1).peekable();
    // Cargo passes the subcommand name as the first argument.
    if args.peek().is_some_and(|arg| arg == "ctverify") {
        args.next();
    }

    let args: Vec<_> = args.collect();
    let args = match args.as_slice() {
        [] => return run_defaults(),
        [flag] if flag == "--help" || flag == "-h" || flag == "help" => {
            println!("{HELP}");
            return Ok(0);
        }
        [flag] if flag == "--version" || flag == "-V" => {
            println!("ctverify {}", env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
        // Use the same help path for `help run` and `run --help`, including --build.
        [help, command] if help == "help" => vec![command.clone(), "--help".into()],
        _ => args,
    };
    Ok(generate::run(args)?.code().unwrap_or(1))
}

fn run_defaults() -> io::Result<i32> {
    let backends = generate::default_backends()?;
    if backends.is_empty() {
        eprintln!("{HELP}");
        return Ok(2);
    }

    // Attempt every backend and keep the first failure, including setup errors.
    let mut code = 0;
    for backend in backends {
        let command = if backend == "binsec" { "run" } else { &backend };
        eprintln!("ctverify: {backend}");
        let result = match generate::run(vec![command.into()]) {
            Ok(status) => status.code().unwrap_or(1),
            Err(err) => {
                eprintln!("error: {backend}: {err}");
                1
            }
        };
        if code == 0 {
            code = result;
        }
    }
    Ok(code)
}
