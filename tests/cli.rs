//! Exercise the CLI without installing any backends.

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

#[cfg(unix)]
#[test]
fn run_falls_back_to_opam() {
    use std::{env, fs, os::unix::fs::PermissionsExt, process};

    let dir = env::temp_dir().join(format!("ctverify-opam-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    // Ubuntu's echo rejects invocation under a different executable name.
    let stub = |name: &str| {
        let path = dir.join(name);
        fs::write(&path, "#!/bin/sh\nprintf '%s\\n' \"$*\"\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    };
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_cargo-ctverify"))
            .current_dir(&dir)
            .env("PATH", &dir)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };

    let args = ["run", "--timeout", "120"];
    stub("cargo-checkct");
    assert_eq!(run(&args), "run --timeout 120\n");
    stub("opam");
    assert_eq!(run(&args), "exec -- cargo-checkct run --timeout 120\n");
    assert_eq!(run(&["init"]), "init\n");
    assert!(run(&["run", "--help"]).starts_with("run --help\n"));
    stub("binsec");
    assert_eq!(run(&args), "run --timeout 120\n");
    fs::remove_dir_all(dir).unwrap();
}
