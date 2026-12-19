//! Build and run a standalone driver on concrete inputs.

use super::{Workspace, callgrind, config, directory, generate, standalone, take_build, wasmcop};
use std::{
    ffi::OsString,
    fs, io,
    path::Path,
    process::{self, Command, ExitStatus},
};

pub(super) enum Backend<'a> {
    Wasmcop(&'a mut super::Output),
    Callgrind,
}

pub(super) fn cargo(dir: &Path, out: &Path) -> Command {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(dir)
        .env("CARGO_TARGET_DIR", out)
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("RUSTUP_TOOLCHAIN")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS");
    cmd
}

pub(super) fn run(mut args: Vec<OsString>, mut backend: Backend<'_>) -> io::Result<ExitStatus> {
    if matches!(backend, Backend::Callgrind) {
        if let Some(separator) = args.iter().position(|arg| arg == "--") {
            return callgrind::existing(args, separator);
        }
    }
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!(
            "cargo ctverify {} [--dir PATH] [--build NAME]",
            args[0].to_string_lossy()
        );
        if matches!(backend, Backend::Wasmcop(_)) {
            println!("  -v, --verbose       Show the full Wasmcop output");
            println!("      --color <WHEN>  Color output: auto, always, or never");
        } else {
            println!("{}", callgrind::USAGE);
        }
        return Ok(ExitStatus::default());
    }
    let selected = take_build(&mut args)?;
    let (dir, range) = directory(&args).ok_or_else(|| io::Error::other("invalid --dir"))?;
    args.drain(range);
    if args.len() != 1 {
        return Err(io::Error::other("expected only --dir and --build"));
    }
    let checks = dir.join("ctverify");
    let has_standalone = standalone(&checks)?;
    let workspace_driver = !has_standalone
        && matches!(backend, Backend::Wasmcop(_))
        && dir.join("checkct/Cargo.toml").is_file();
    if !has_standalone && !workspace_driver {
        let root = std::path::absolute(&dir)?;
        let hint = if dir.as_os_str() == "." && root.ends_with("ctverify") && standalone(&root)? {
            "use `--dir ..` to select the parent crate"
        } else {
            "run from the crate root or pass `--dir <crate-root>`"
        };
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "could not find `ctverify/driver.rs` or `ctverify/config.toml` in `{}`\nhelp: {hint}",
                root.display()
            ),
        ));
    }
    if workspace_driver && selected.is_some() {
        return Err(io::Error::other(
            "--build requires a standalone ctverify driver",
        ));
    }
    let mut builds = config::load(&checks, selected.as_deref())?;
    if builds.is_empty() {
        builds.push(config::Build::baseline());
    }

    if matches!(backend, Backend::Wasmcop(_)) {
        wasmcop::doctor()?;
    }

    let target = checks.join("target");
    fs::create_dir_all(&target)?;
    let root = target
        .canonicalize()?
        .join(format!("ctverify-{}", process::id()));
    fs::create_dir(&root)?;
    let workspace = Workspace(root);
    let generated = generate(&workspace.0, &checks, None)?;
    let host;
    let (triple, main, attribute) = match backend {
        Backend::Wasmcop(_) => {
            fs::write(
                generated.join("checkct_macros/src/wasmcop.rs"),
                include_str!("../../../templates/wasmcop.rs"),
            )?;
            (
                wasmcop::TARGET,
                "#![no_std]\n#![no_main]\nmod driver;\ncheckct_macros::wasmcop!();\n",
                include_str!("../../../templates/wasmcop_attr.rs"),
            )
        }
        Backend::Callgrind => {
            host = callgrind::host(&generated)?;
            (
                host.as_str(),
                include_str!("../../../templates/callgrind.rs"),
                include_str!("../../../templates/callgrind_attr.rs"),
            )
        }
    };
    fs::write(generated.join("driver/src/main.rs"), main)?;
    fs::write(
        generated.join("checkct_macros/src/rng.rs"),
        include_str!("../../../templates/rng.rs"),
    )?;
    fs::write(generated.join("checkct_macros/src/lib.rs"), attribute)?;

    // Build into a fresh directory so a failed build can never leave a
    // previous run's driver available for analysis.
    let out = workspace.0.join("build");
    let release = out.join(triple).join("release");
    if let (true, Backend::Wasmcop(output)) = (workspace_driver, &mut backend) {
        return wasmcop::workspace(&dir, &generated, &out, output);
    }
    let driver = super::Driver::new(generated, &dir)?;
    for build in builds {
        driver.configure(&build)?;
        for level in &build.opt_levels {
            for mode in &build.overflow_checks {
                let mut cargo = cargo(&driver.generated.join("driver"), &out);
                cargo.args(["rustc", "--release", "--bin", "driver", "--target", triple]);
                let mut label = format!("{} {triple}", build.name);
                let flags = build.flags_for(triple);
                if !flags.is_empty() {
                    let flags = toml::Value::from(flags);
                    cargo
                        .arg("--config")
                        .arg(format!("target.{triple}.rustflags={flags}"));
                }
                if let Some(level) = level {
                    cargo.env("CARGO_PROFILE_RELEASE_OPT_LEVEL", level);
                    label.push_str(&format!(" opt-level={level}"));
                }
                if let Some(mode) = mode {
                    cargo.env("CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS", mode.to_string());
                    label.push_str(&format!(" overflow-checks={mode}"));
                }
                if matches!(backend, Backend::Callgrind) {
                    // Use libtest to enumerate and run each check in isolation.
                    cargo
                        .env("CARGO_PROFILE_RELEASE_PANIC", "unwind")
                        .args(["--", "--test"]);
                }
                match &backend {
                    Backend::Wasmcop(output) => output.prepare(&mut cargo, Some(&label))?,
                    Backend::Callgrind => eprintln!("ctverify: {label}"),
                }
                let status = cargo.status()?;
                if !status.success() {
                    return Ok(status);
                }
                match &mut backend {
                    Backend::Wasmcop(output) => {
                        wasmcop::check(&release.join("driver.wasm"), output)?
                    }
                    Backend::Callgrind => callgrind::check(&release)?,
                }
            }
        }
    }
    Ok(ExitStatus::default())
}
