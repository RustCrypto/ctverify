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

#[test]
fn callgrind_requires_distinct_cases_and_a_binary() {
    let run = |cases: &str, command: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_cargo-ctverify"))
            .env("PATH", "")
            .args(["callgrind", "--function", "decode", "--cases", cases, "--"])
            .args(command)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        String::from_utf8(out.stderr).unwrap()
    };
    for cases in ["KEY", "=1,2", "KEY=1", "KEY=1,", "KEY=1,1"] {
        assert!(run(cases, &["missing"]).contains("--cases VAR="));
    }
    assert!(run("KEY=0,1", &[]).contains("--cases VAR="));
    assert!(run("KEY=0,1", &["missing-binary", "--help"]).contains("missing-binary"));
}

#[test]
fn missing_driver() {
    let error = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_cargo-ctverify"))
            .current_dir("tests/fixtures/ctverify")
            .env("PATH", "")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        let msg = String::from_utf8(out.stderr).unwrap();
        assert!(msg.starts_with("error: could not find"), "{msg}");
        assert!(msg.contains("ctverify/driver.rs") && msg.contains("ctverify/config.toml"));
        msg
    };
    assert!(error(&["wasmcop"]).contains("--dir .."));
    let msg = error(&["callgrind", "--dir", "missing-crate"]);
    assert!(msg.contains("missing-crate") && msg.contains("--dir <crate-root>"));
}

#[cfg(unix)]
#[test]
fn default_backends() {
    use std::{env, fs, os::unix::fs::PermissionsExt, process};

    let dir = env::temp_dir().join(format!("ctverify-defaults-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    fs::create_dir(dir.join("ctverify")).unwrap();
    let config = dir.join("ctverify/config.toml");
    let run = |args: &[&str], code| {
        let out = Command::new(env!("CARGO_BIN_EXE_cargo-ctverify"))
            .current_dir(&dir)
            .env_clear()
            .env("PATH", &dir)
            .arg("ctverify")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        String::from_utf8(out.stderr).unwrap()
    };
    assert!(run(&[], 2).contains("Usage:"));
    fs::write(&config, "default = []").unwrap();
    assert!(run(&[], 2).contains("Usage:"));

    let missing = run(&["wasmcop"], 1);
    assert!(missing.contains("`wasmcop` not found in PATH"), "{missing}");
    assert!(missing.contains("help: "), "{missing}");
    assert!(!dir.join("ctverify/target").exists());
    assert!(run(&["callgrind"], 1).contains("could not run `cargo-checkct init`"));

    // A persistent BINSEC workspace skips init. Sampling still needs it.
    fs::create_dir(dir.join("checkct")).unwrap();
    fs::write(dir.join("checkct/Cargo.toml"), "").unwrap();
    let stub = dir.join("cargo-checkct");
    fs::write(&stub, "#!/bin/sh\nprintf '%s\\n' \"$1\" >&2\nexit 23\n").unwrap();
    fs::set_permissions(stub, fs::Permissions::from_mode(0o700)).unwrap();

    fs::write(&config, "default = ['binsec', 'wasmcop']").unwrap();
    let log = run(&[], 23);
    assert!(log.contains("run\nctverify: wasmcop\n"), "{log}");
    assert!(log.contains("`wasmcop` not found in PATH"), "{log}");
    assert_eq!(run(&["run"], 23), "run\n");

    let wasm = dir.join("wasmcop");
    fs::write(
        &wasm,
        "#!/bin/sh\necho 'runner missing'\necho 'details' >&2\nexit 2\n",
    )
    .unwrap();
    fs::set_permissions(wasm, fs::Permissions::from_mode(0o700)).unwrap();
    let log = run(&["wasmcop"], 1);
    assert!(log.contains("`wasmcop doctor` failed") && log.contains("runner missing\ndetails"));

    fs::write(&config, "default = ['callgrind', 'binsec']").unwrap();
    let log = run(&[], 1);
    assert!(log.starts_with("ctverify: callgrind\ninit\n"), "{log}");
    assert!(log.ends_with("ctverify: binsec\nrun\n"), "{log}");
    fs::remove_dir_all(dir).unwrap();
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

#[cfg(unix)]
#[test]
fn compact_run_output() {
    use std::{env, fs, os::unix::fs::PermissionsExt, process};

    let dir = env::temp_dir().join(format!("ctverify-output-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    let stub = dir.join("cargo-checkct");
    fs::write(
        &stub,
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >&2\nprintf '%s' \"$LOG\"\nexit \"$CODE\"\n",
    )
    .unwrap();
    fs::set_permissions(stub, fs::Permissions::from_mode(0o700)).unwrap();

    let run = |args: &[&str], log: &str, code: i32| {
        let output = process::Command::new(env!("CARGO_BIN_EXE_cargo-ctverify"))
            .current_dir(&dir)
            .env_clear()
            .env("PATH", &dir)
            .env("LOG", log)
            .env("CODE", code.to_string())
            .arg("run")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code), "{output:?}");
        let backend = if args.contains(&"--skip-unknown") {
            "run --skip-unknown\n"
        } else {
            "run\n"
        };
        assert!(String::from_utf8_lossy(&output.stderr).contains(backend));
        String::from_utf8(output.stdout).unwrap()
    };

    let report = |status: &str| {
        format!(
            "Driver driver, target thumbv6m-none-eabi, entrypoint driver::driver::select:
  Running: binsec
  detailed log
  => {status}

Summary:
  driver  target               entrypoint              status
  driver  thumbv6m-none-eabi   driver::driver::select  {status}
{}\n",
            status.to_ascii_uppercase()
        )
    };
    let secure = report("secure");
    let compact = run(&[], &secure, 0);
    assert!(compact.contains("select") && compact.contains("thumbv6m-none-eabi"));
    assert!(compact.contains("... ok") && !compact.contains("detailed log"));
    assert!(!compact.contains('\x1b'));
    assert!(!run(&["--color=never"], &secure, 0).contains('\x1b'));
    assert!(run(&["--color", "always"], &secure, 0).contains("\x1b["));
    assert_eq!(run(&["-v"], &secure, 0), secure);
    assert_eq!(run(&["--verbose"], &secure, 0), secure);

    let failure = report("insecure");
    let output = run(&[], &failure, 23);
    assert!(output.contains("FAILED") && output.contains(&failure));

    let unknown = report("unknown");
    let output = run(&["--skip-unknown"], &unknown, 0);
    assert!(output.contains("test result: unknown") && output.contains(&unknown));
    assert!(!output.contains("test result: ok"));

    // A nonzero exit or an unfamiliar or incomplete report must keep the log.
    assert!(run(&[], &secure, 23).contains(&secure));
    let truncated = secure.split_once("  =>").unwrap().0;
    assert!(run(&[], truncated, 0).contains(truncated));
    let future = secure.replace("=> secure", "=> changed");
    assert!(run(&[], &future, 0).contains(&future));
    let incomplete = secure.trim_end_matches("SECURE\n");
    assert!(run(&[], incomplete, 0).contains(incomplete));
    fs::remove_dir_all(dir).unwrap();
}
