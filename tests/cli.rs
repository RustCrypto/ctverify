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
