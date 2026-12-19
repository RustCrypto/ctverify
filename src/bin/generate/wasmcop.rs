//! Check Wasmer's native code for the paths exercised by Wasmcop.

use std::{
    env::consts,
    ffi::OsString,
    io,
    path::Path,
    process::{Command, ExitStatus},
};

pub(super) const TARGET: &str = "wasm32-unknown-unknown";

/// Keep the checked-in driver's dependencies, workspace, and lockfile. Only
/// the host proc macro comes from the generated project. Pass it to the
/// driver alone so Cargo builds the library normally for wasm32.
pub(super) fn workspace(
    dir: &Path,
    generated: &Path,
    out: &Path,
    display: &mut super::Output,
) -> io::Result<ExitStatus> {
    // Resolve both invocations from the library so rustup uses the same
    // compiler for the proc macro and the driver, even with a pinned nightly
    // and build-std settings under checkct/.
    let mut macros = super::sampled::cargo(dir, out);
    macros
        .args([
            "build",
            "--release",
            "-p",
            "checkct_macros",
            "--manifest-path",
        ])
        .arg(generated.join("Cargo.toml"));
    display.prepare(&mut macros, None)?;
    let status = macros.status()?;
    if !status.success() {
        return Ok(status);
    }

    let dylib = out.join("release").join(format!(
        "{}checkct_macros{}",
        consts::DLL_PREFIX,
        consts::DLL_SUFFIX
    ));
    let mut external = OsString::from("ctverify_macros=");
    external.push(dylib);

    // cargo-checkct init creates a virtual workspace with a driver member.
    // cargo rustc needs the package manifest, even with --bin driver.
    let member = "checkct/driver/Cargo.toml";
    let manifest = if dir.join(member).try_exists()? {
        member
    } else {
        "checkct/Cargo.toml"
    };
    let mut driver = super::sampled::cargo(dir, out);
    driver
        .env("CARGO_PROFILE_RELEASE_PANIC", "abort")
        .args(["rustc", "--locked", "--manifest-path", manifest])
        .args(["--release", "--bin", "driver", "--target", TARGET])
        .args(["--", "--cfg", "ctverify_wasmcop", "--extern"])
        .arg(external);
    display.prepare(&mut driver, Some(&format!("driver {TARGET}")))?;
    let status = driver.status()?;
    if status.success() {
        check(&out.join(TARGET).join("release/driver.wasm"), display)?;
    }
    Ok(status)
}

/// Check Wasmcop, its runner, and Valgrind once before building any drivers.
pub(super) fn doctor() -> io::Result<()> {
    let report = Command::new("wasmcop").arg("doctor").output().map_err(|err| {
        if err.kind() != io::ErrorKind::NotFound {
            return io::Error::new(err.kind(), format!("could not run `wasmcop doctor`: {err}"));
        }
        let hint = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            "install both tools with `cargo install --locked --version '=0.1.0' --no-default-features wasmcop wasmcop-runner`"
        } else {
            "run this backend on x86-64 Linux with AVX2, or use `cargo ctverify run` for BINSEC"
        };
        io::Error::new(err.kind(), format!("`wasmcop` not found in PATH\nhelp: {hint}"))
    })?;
    if !report.status.success() {
        return Err(io::Error::other(format!(
            "`wasmcop doctor` failed ({})\n{}{}",
            report.status,
            String::from_utf8_lossy(&report.stdout),
            String::from_utf8_lossy(&report.stderr),
        )));
    }
    Ok(())
}

fn calls(list: &str) -> io::Result<Vec<&str>> {
    let mut lines = list.lines();
    if lines.next() != Some("functions:") {
        return Err(io::Error::other("unexpected wasmcop list output"));
    }
    let mut calls = Vec::new();
    let mut rng = false;
    let mut complete = false;
    for line in lines {
        if line.starts_with("memory:") {
            complete = true;
            break;
        }
        let name = line.trim();
        if name == "__ctverify_private_rand_v1() -> i32" {
            rng = true;
        } else if name.starts_with("__ctverify_probe_") {
            if !name.ends_with("()") {
                return Err(io::Error::other(format!(
                    "expected a zero-argument check: {name}"
                )));
            }
            calls.push(name);
        }
    }
    // A legacy BINSEC harness reads fixed addresses, which would just be
    // ordinary linear memory here. Require the generated Wasmcop RNG hook.
    if !complete || !rng || calls.is_empty() {
        return Err(io::Error::other(
            "incomplete Wasm driver or no checks found",
        ));
    }
    Ok(calls)
}

pub(super) fn check(module: &Path, display: &mut super::Output) -> io::Result<()> {
    let output = Command::new("wasmcop").arg("list").arg(module).output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "wasmcop list failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let text = String::from_utf8(output.stdout).map_err(io::Error::other)?;
    let calls = calls(&text)?;
    // One invocation per compiler so a skipped backend cannot be hidden
    // by the other backend succeeding.
    let mut failed = false;
    for backend in ["cranelift", "singlepass"] {
        eprintln!("ctverify: Wasmcop {backend}, {} checks", calls.len());
        let mut cmd = Command::new("wasmcop");
        cmd.arg("check").arg(module).args([
            "--backend",
            backend,
            "--cpu",
            "avx2",
            "--iterations",
            "4",
            "--seed",
            "1",
        ]);
        for call in &calls {
            cmd.arg("--call").arg(call);
        }
        let status = display.wasmcop(&mut cmd, backend, &calls)?;
        if !status.success() {
            eprintln!("wasmcop {backend} failed ({status})");
            failed = true;
        }
    }
    if failed {
        return Err(io::Error::other("Wasmcop checks failed or were incomplete"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_hooks_and_preserve_distinct_exports() {
        let list = "functions:\n  __ctverify_private_rand_v1() -> i32\n  __ctverify_probe_0_add()\n  __ctverify_probe_1_add()\nmemory: can use buffers\n";
        assert_eq!(
            calls(list).unwrap(),
            ["__ctverify_probe_0_add()", "__ctverify_probe_1_add()"]
        );
        for bad in ["private_rand_v1", "probe_", "memory:", "add()"] {
            let replacement = if bad == "add()" { "add(i32)" } else { "" };
            assert!(calls(&list.replace(bad, replacement)).is_err());
        }
    }
}
