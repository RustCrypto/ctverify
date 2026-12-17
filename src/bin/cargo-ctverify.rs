//! Forward `cargo ctverify` commands to `cargo-checkct`.

#![forbid(unsafe_code)]

use std::{env, io, process};

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1).peekable();
    // Cargo passes the subcommand name as the first argument.
    if args.peek().is_some_and(|arg| arg == "ctverify") {
        args.next();
    }

    let status = process::Command::new("cargo-checkct").args(args).status()?;
    process::exit(status.code().unwrap_or(1))
}
