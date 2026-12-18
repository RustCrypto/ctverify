//! Top-level help and version must work before installing any backend.

#![cfg(feature = "cli")]

use std::process::Command;

fn stdout(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-ctverify"))
        .env("PATH", "")
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn help() {
    let help = stdout(&["ctverify", "--help"]);
    assert_eq!(help, stdout(&["-h"]));
    assert_eq!(help, stdout(&["help"]));
    for command in ["run", "wasmcop", "callgrind", "init", "add"] {
        assert!(help.contains(command));
    }
    for command in ["wasmcop", "callgrind"] {
        assert_eq!(stdout(&["help", command]), stdout(&[command, "--help"]));
    }
}

#[test]
fn version() {
    let version = stdout(&["ctverify", "--version"]);
    assert_eq!(version, stdout(&["-V"]));
    assert_eq!(
        version.trim(),
        concat!("ctverify ", env!("CARGO_PKG_VERSION"))
    );
}
