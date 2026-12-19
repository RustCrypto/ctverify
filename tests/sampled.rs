//! Opt-in smoke tests with real tools. Run with `cargo test --test sampled -- --ignored`.

#![cfg(feature = "cli")]

use std::{env, fs, process::Command};

fn exercise(backend: &str, diagnostic: &str) {
    let dir = env::temp_dir().join(format!("ctverify-{backend}-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::create_dir(dir.join("src")).unwrap();
    fs::create_dir(dir.join("ctverify")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = 'sample'\nversion = '0.0.0'\nedition = '2024'\n[features]\ndefault = []\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/lib.rs"),
        r#"#![no_std]
        #[cfg(feature = "default")]
        pub fn add(x: u8, y: u8) -> u8 { x.wrapping_add(y) }
        #[cfg(not(feature = "default"))]
        pub fn invert(x: u8) -> u8 { !x }
        "#,
    )
    .unwrap();
    let run = |source: &str| {
        fs::write(dir.join("ctverify/driver.rs"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_cargo-ctverify"))
            .env("CARGO_TERM_COLOR", "never")
            .arg(backend)
            .arg("--dir")
            .arg(&dir)
            .output()
            .unwrap()
    };

    // Each driver can only compile with its own feature selection.
    fs::write(
        dir.join("ctverify/config.toml"),
        r#"[build.bare]
        driver = "bare.rs"
        default-features = false
        driver-opt-level = 0
        [build.release]
        "#,
    )
    .unwrap();
    fs::write(
        dir.join("ctverify/bare.rs"),
        "ctverify::check! { fn invert(secret x: u8) -> u8 { sample::invert(x) } }",
    )
    .unwrap();
    let pass =
        run("ctverify::check! { fn add(secret x: u8, public y: u8) -> u8 { sample::add(x, y) } }");
    fs::remove_file(dir.join("ctverify/config.toml")).unwrap();
    let fail = run(r#"
        #[inline(never)]
        fn extra(x: u8) { core::hint::black_box(x); }

        ctverify::check! {
            fn branch(secret x: u8, public y: u8) -> u8 {
                if x & 1 == 0 { extra(y); }
                x
            }
        }
    "#);
    fs::remove_dir_all(dir).unwrap();
    assert!(pass.status.success(), "{pass:?}");
    let log = String::from_utf8_lossy(&pass.stderr);
    let prefix = if backend == "wasmcop" {
        "Verifying"
    } else {
        "ctverify:"
    };
    for build in ["bare", "release"] {
        assert!(log.contains(&format!("{prefix} {build} ")), "{log}");
    }
    if backend == "wasmcop" {
        let out = String::from_utf8_lossy(&pass.stdout);
        assert_eq!(out.matches("test result: ok").count(), 4, "{out}");
        assert!(out.contains("[cranelift] ... ok") && out.contains("[singlepass] ... ok"));
    }
    assert!(!fail.status.success(), "{fail:?}");
    assert!(
        [fail.stdout, fail.stderr]
            .iter()
            .any(|out| String::from_utf8_lossy(out).contains(diagnostic)),
        "missing {diagnostic}"
    );
}

#[test]
#[ignore = "requires cargo-checkct, wasm32-unknown-unknown, Wasmcop, and Valgrind"]
fn wasmcop() {
    exercise("wasmcop", "BRANCH");
}

#[test]
#[ignore = "requires cargo-checkct, wasm32-unknown-unknown, Wasmcop, and Valgrind"]
fn wasmcop_workspace() {
    // A package in the library workspace, then cargo-checkct's own workspace.
    exercise_workspace("", "checkct");
    exercise_workspace("checkct", "driver");
}

fn exercise_workspace(root: &str, member: &str) {
    let dir = env::temp_dir().join(format!("ctverify-workspace-{}", std::process::id()));
    let workspace = dir.join(root);
    let checks = workspace.join(member);
    fs::create_dir_all(checks.join("src")).unwrap();
    fs::write(
        workspace.join("Cargo.toml"),
        format!("[workspace]\nmembers = ['{member}']\nresolver = '3'\n[workspace.dependencies]\nrand_core = '0.10'\n"),
    )
    .unwrap();
    fs::write(
        checks.join("Cargo.toml"),
        r#"[package]
        name = "driver"
        version = "0.0.0"
        edition = "2024"
        [dependencies]
        rand_core.workspace = true
        rand_core_09 = { package = "rand_core", version = "0.9" }
        rand_core_06 = { package = "rand_core", version = "0.6" }
        "#,
    )
    .unwrap();
    fs::write(
        checks.join("src/main.rs"),
        r#"#![no_std]
        #![no_main]
        #[cfg(ctverify_wasmcop)]
        extern crate ctverify_macros as checkct_macros;
        checkct_macros::wasmcop!();
        #[checkct_macros::checkct]
        pub fn add() {
            core::hint::black_box(rng::PrivateRng.next_u32().wrapping_add(1));
        }"#,
    )
    .unwrap();
    assert!(
        Command::new("cargo")
            .current_dir(&workspace)
            .arg("generate-lockfile")
            .status()
            .unwrap()
            .success()
    );
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-ctverify"))
        .args(["wasmcop", "--dir"])
        .arg(&dir)
        .output()
        .unwrap();
    assert!(!checks.join("Cargo.lock").exists());
    fs::remove_dir_all(dir).unwrap();
    assert!(output.status.success(), "{output:?}");
    let results = String::from_utf8_lossy(&output.stdout);
    assert_eq!(results.matches("test result: ok").count(), 2, "{results}");
}

#[test]
#[ignore = "requires cargo-checkct and Valgrind with Callgrind"]
fn callgrind() {
    exercise("callgrind", "instruction counts differ");
}

// The child libtest process only enters the measured function if it received
// one of the requested cases. A missing case must not yield an empty success.
#[inline(never)]
fn measure_case(value: u8) {
    std::hint::black_box(value);
}

#[test]
#[ignore = "run by callgrind_binary"]
fn existing_test() {
    if let Ok(case) = env::var("CTVERIFY_TEST_CASE") {
        measure_case(case.parse().unwrap());
    }
}

#[test]
#[ignore = "requires Valgrind with Callgrind"]
fn callgrind_binary() {
    let run = |cases: &str| {
        Command::new(env!("CARGO_BIN_EXE_cargo-ctverify"))
            .args([
                "callgrind",
                "--function",
                "sampled::measure_case",
                "--cases",
                cases,
                "--",
            ])
            .arg(env::current_exe().unwrap())
            .args(["--exact", "--ignored", "existing_test"])
            .output()
            .unwrap()
    };
    let ok = run("CTVERIFY_TEST_CASE=0,15");
    assert!(ok.status.success(), "{ok:?}");
    let failed = run("CTVERIFY_TEST_CASE=0,invalid");
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("CTVERIFY_TEST_CASE=invalid"));
}
