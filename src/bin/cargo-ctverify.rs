//! Run handwritten checks using the installed `cargo-checkct` templates.

#![forbid(unsafe_code)]

mod generate;

use std::{env, io, process};

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1).peekable();
    // Cargo passes the subcommand name as the first argument.
    if args.peek().is_some_and(|arg| arg == "ctverify") {
        args.next();
    }

    let status = generate::run(args.collect())?;
    process::exit(status.code().unwrap_or(1))
}
