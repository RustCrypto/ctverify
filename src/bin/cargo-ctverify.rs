//! Check Rust code for constant-time behavior.

#![forbid(unsafe_code)]

mod generate;

use std::{env, io, process};

const HELP: &str = "\
Check Rust code for constant-time behavior

Usage: cargo ctverify <COMMAND>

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

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1).peekable();
    // Cargo passes the subcommand name as the first argument.
    if args.peek().is_some_and(|arg| arg == "ctverify") {
        args.next();
    }

    let args: Vec<_> = args.collect();
    let args = match args.as_slice() {
        [] => {
            eprintln!("{HELP}");
            process::exit(2);
        }
        [flag] if flag == "--help" || flag == "-h" || flag == "help" => {
            println!("{HELP}");
            return Ok(());
        }
        [flag] if flag == "--version" || flag == "-V" => {
            println!("ctverify {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        // Use the same help path for `help run` and `run --help`, including --build.
        [help, command] if help == "help" => vec![command.clone(), "--help".into()],
        _ => args,
    };
    let status = generate::run(args)?;
    process::exit(status.code().unwrap_or(1))
}
