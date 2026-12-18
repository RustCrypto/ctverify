//! Generate a temporary workspace shared by the selected builds.

mod callgrind;
mod config;
mod output;
mod sampled;
mod wasmcop;

use output::Output;
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{self, Command, ExitStatus, Stdio},
};

struct Workspace(PathBuf);

impl Drop for Workspace {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_dir_all(&self.0) {
            eprintln!("could not remove {}: {err}", self.0.display());
        }
    }
}

/// Leave existing workspaces and all other subcommands to cargo-checkct.
pub(super) fn run(mut args: Vec<OsString>) -> io::Result<ExitStatus> {
    if args.first().is_some_and(|arg| arg == "callgrind") {
        return sampled::run(args, sampled::Backend::Callgrind);
    }
    let wasm = args.first().is_some_and(|arg| arg == "wasmcop");
    if !wasm && !args.first().is_some_and(|arg| arg == "run") {
        return Command::new("cargo-checkct").args(args).status();
    }
    let mut output = Output::parse(&mut args)?;
    let status = if wasm {
        sampled::run(args, sampled::Backend::Wasmcop(&mut output))
    } else {
        verify(args, &mut output)
    };
    output.finish()?;
    status
}

fn verify(mut args: Vec<OsString>, output: &mut Output) -> io::Result<ExitStatus> {
    let selected = take_build(&mut args)?;
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        let status = Command::new("cargo-checkct").args(args).status()?;
        println!("\n      --build <NAME>  Run one named build from ctverify/config.toml");
        println!("  -v, --verbose       Show the full cargo-checkct output");
        println!("      --color <WHEN>  Color output: auto, always, or never");
        return Ok(status);
    }

    let Some((dir, range)) = directory(&args) else {
        if selected.is_some() {
            return Err(io::Error::other("invalid --dir"));
        }
        return Command::new("cargo-checkct").args(args).status();
    };
    let backend = run_backend();
    let checks = dir.join("ctverify");
    if dir.join("checkct/Cargo.toml").try_exists()? || !standalone(&checks)? {
        if selected.is_some() {
            return Err(io::Error::other(
                "--build requires a standalone ctverify driver",
            ));
        }
        return output.run(backend().args(args), None);
    }
    let mut builds = config::load(&checks, selected.as_deref())?;

    // Only the generated sources and lockfile are temporary. Keep compiled
    // artifacts between runs, including the target-specific builds of core.
    let target = checks.join("target");
    fs::create_dir_all(&target)?;
    let target_dir = match env::var_os("CARGO_TARGET_DIR") {
        Some(path) => path,
        None => target.canonicalize()?.into_os_string(),
    };

    // Never run init on an existing directory, even after an interrupted run.
    let root = target.join(format!("ctverify-{}", process::id()));
    fs::create_dir(&root)?;
    let workspace = Workspace(root);
    let mut driver = generate(&workspace.0, &dir, &checks, Some(&mut builds))?;
    args.splice(
        range,
        ["--dir".into(), workspace.0.clone().into_os_string()],
    );
    let command = || {
        let mut cmd = backend();
        cmd.args(&args).env("CARGO_TARGET_DIR", &target_dir);
        cmd
    };
    if builds.is_empty() {
        driver.select("driver.rs", true)?;
        return output.run(&mut command(), None);
    }

    // Reuse one workspace and lockfile, but never carry flags or profile
    // overrides from one invocation into the next.
    let mut result = None;
    for build in builds {
        driver.configure(&build)?;
        for level in &build.opt_levels {
            for mode in &build.overflow_checks {
                let mut cmd = command();
                let mut label = build.name.clone();
                if build.targets.is_some() {
                    cmd.env_remove("CARGO_BUILD_TARGET");
                }
                if let Some(level) = level {
                    cmd.env("CARGO_PROFILE_RELEASE_OPT_LEVEL", level);
                    label.push_str(&format!(" opt-level={level}"));
                }
                if let Some(mode) = mode {
                    cmd.env("CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS", mode.to_string());
                    label.push_str(&format!(" overflow-checks={mode}"));
                }
                record(&mut result, &mut cmd, &label, output)?;
            }
        }
    }
    result.ok_or_else(|| io::Error::other("no builds selected"))
}

/// Check the active switch once per run. Let opam supply the full switch
/// environment to cargo-checkct without evaluating shell code or retrying
/// a failed verification.
fn run_backend() -> impl Fn() -> Command {
    let binsec = format!("binsec{}", env::consts::EXE_SUFFIX);
    let on_path = env::var_os("PATH")
        .is_some_and(|path| env::split_paths(&path).any(|dir| dir.join(&binsec).is_file()));
    let use_opam = !on_path
        && Command::new("opam")
            .args(["exec", "--", "binsec", "-version"])
            .output()
            .is_ok_and(|out| out.status.success());

    move || {
        if use_opam {
            let mut cmd = Command::new("opam");
            cmd.args(["exec", "--", "cargo-checkct"]);
            cmd
        } else {
            Command::new("cargo-checkct")
        }
    }
}

/// Run all selected builds and preserve the first failure.
fn record(
    result: &mut Option<ExitStatus>,
    cmd: &mut Command,
    label: &str,
    output: &mut Output,
) -> io::Result<()> {
    if let Some(path) = env::var_os("GITHUB_STEP_SUMMARY") {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)?;
        writeln!(file, "## ctverify {label}\n")?;
    }
    let status = output.run(cmd, Some(label))?;
    if result.is_none_or(|previous| previous.success()) {
        *result = Some(status);
    }
    Ok(())
}

fn take_build(args: &mut Vec<OsString>) -> io::Result<Option<String>> {
    take_option(args, "--build")
}

fn take_option(args: &mut Vec<OsString>, option: &str) -> io::Result<Option<String>> {
    let mut selected = None;
    let mut i = 0;
    while i < args.len() {
        let name = if args[i] == option {
            args.remove(i);
            args.get(i).and_then(|arg| arg.to_str())
        } else if let Some(value) = args[i]
            .to_str()
            .and_then(|arg| arg.strip_prefix(option)?.strip_prefix('='))
        {
            Some(value)
        } else {
            i += 1;
            continue;
        };
        let name = name
            .filter(|s| !s.is_empty() && !s.starts_with('-'))
            .ok_or_else(|| io::Error::other(format!("{option} requires a value")))?;
        if selected.replace(name.to_owned()).is_some() {
            return Err(io::Error::other(format!("specify {option} only once")));
        }
        args.remove(i);
    }
    Ok(selected)
}

/// Locate the directory argument so we can replace it without reparsing the
/// verifier's other options. Let cargo-checkct diagnose missing values.
fn directory(args: &[OsString]) -> Option<(PathBuf, std::ops::Range<usize>)> {
    for (i, arg) in args.iter().enumerate() {
        if arg == "--dir" || arg == "-d" {
            let path = args.get(i + 1)?;
            if path.is_empty() || path.as_encoded_bytes().starts_with(b"-") {
                return None;
            }
            return Some((PathBuf::from(path), i..i + 2));
        }
        let s = arg.to_str()?;
        if let Some(path) = s
            .strip_prefix("--dir=")
            .or_else(|| s.strip_prefix("-d="))
            .or_else(|| s.strip_prefix("-d"))
        {
            return (!path.is_empty()).then(|| (PathBuf::from(path), i..i + 1));
        }
    }
    Some((PathBuf::from("."), args.len()..args.len()))
}

fn standalone(checks: &Path) -> io::Result<bool> {
    Ok(checks.join("driver.rs").try_exists()? || checks.join("config.toml").try_exists()?)
}

pub(super) fn default_backends() -> io::Result<Vec<String>> {
    Ok(config::read(Path::new("ctverify"), None)?.backends)
}

struct Driver {
    generated: PathBuf,
    library: PathBuf,
    explicit_target: bool,
    last_default_features: Option<bool>,
}

impl Driver {
    fn configure(&mut self, build: &config::Build) -> io::Result<()> {
        fs::write(
            self.generated.join(".cargo/config.toml"),
            build.cargo_config()?,
        )?;
        self.select(&build.driver, build.default_features)
    }

    fn select(&mut self, name: &str, default_features: bool) -> io::Result<()> {
        let driver = self.generated.join("driver");
        let source = self.library.join("ctverify").join(name);
        fs::copy(&source, driver.join("src/driver.rs"))
            .map_err(|err| io::Error::new(err.kind(), format!("{}: {err}", source.display())))?;

        // Cargo updates the existing path dependency and the shared lockfile
        // only when the library's feature selection changes.
        if self.last_default_features == Some(default_features) {
            return Ok(());
        }
        let mut cargo = Command::new("cargo");
        if self.explicit_target {
            cargo.env_remove("CARGO_BUILD_TARGET");
        }
        cargo
            .current_dir(&driver)
            .env_remove("RUSTUP_TOOLCHAIN")
            .args(["add", "--quiet", "--path"])
            .arg(&self.library);
        if !default_features {
            cargo.arg("--no-default-features");
        } else if self.last_default_features == Some(false) {
            cargo.arg("--default-features");
        }
        if !cargo.status()?.success() {
            return Err(io::Error::other("could not add the library under test"));
        }
        self.last_default_features = Some(default_features);
        Ok(())
    }
}

fn generate(
    root: &Path,
    library: &Path,
    checks: &Path,
    builds: Option<&mut [config::Build]>,
) -> io::Result<Driver> {
    // `init` adds its parent crate to the driver. Make that the exact macro
    // library shipped with this CLI, even when running an unpublished revision.
    fs::create_dir(root.join("src"))?;
    fs::write(root.join("src/lib.rs"), include_str!("../../lib.rs"))?;
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"ctverify\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
    )?;
    let status = Command::new("cargo-checkct")
        .args(["init", "--dir"])
        .arg(root)
        // The temporary parent is not the library being verified.
        .stdout(Stdio::null())
        .status()
        .map_err(|err| {
            io::Error::new(
                err.kind(),
                format!("could not run `cargo-checkct init`: {err}"),
            )
        })?;
    if !status.success() {
        return Err(io::Error::other("cargo-checkct init failed"));
    }

    let generated = root.join("checkct");
    let explicit_target = builds
        .as_ref()
        .is_none_or(|list| list.iter().any(|b| b.targets.is_some()));
    let sampled = builds.is_none();
    if let Some(builds) = builds {
        config::prepare(checks, &generated, builds)?;
    } else {
        // The native linker flags and build-std settings belong to BINSEC.
        fs::remove_file(generated.join(".cargo/config.toml"))?;
    }
    if sampled
        || checks.join("rust-toolchain.toml").try_exists()?
        || checks.join("rust-toolchain").try_exists()?
    {
        fs::remove_file(generated.join("rust-toolchain.toml"))?;
    }

    let driver = generated.join("driver");
    if checks.join("driver").is_dir() {
        copy_modules(&checks.join("driver"), &driver.join("src/driver"))?;
    }

    Ok(Driver {
        generated,
        library: library.canonicalize()?,
        explicit_target,
        last_default_features: None,
    })
}

fn copy_modules(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_modules(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target)?;
        } else {
            return Err(io::Error::other(format!(
                "unsupported file: {}",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consume_only_the_build_selector() {
        for option in ["--build avx2", "--build=avx2"] {
            let mut args = vec!["run".into(), "--dir=lib".into()];
            args.extend(option.split_whitespace().map(OsString::from));
            args.push("--all-leaks".into());
            assert_eq!(take_build(&mut args).unwrap().as_deref(), Some("avx2"));
            assert_eq!(args, ["run", "--dir=lib", "--all-leaks"]);
        }
        for options in [
            "--build",
            "--build=",
            "--build --dir",
            "--build a --build=b",
        ] {
            let mut args = options.split_whitespace().map(OsString::from).collect();
            assert!(take_build(&mut args).is_err());
        }
    }

    #[test]
    fn replace_only_the_driver_directory() {
        for options in ["-d lib", "--dir lib", "--dir=lib", "-dlib", "-d=lib"] {
            let mut args = vec!["run".into(), "--skip-unknown".into()];
            args.extend(options.split_whitespace().map(OsString::from));
            args.push("--all-leaks".into());
            let (dir, range) = directory(&args).unwrap();
            assert_eq!(dir, Path::new("lib"));
            args.drain(range);
            assert_eq!(args, ["run", "--skip-unknown", "--all-leaks"]);
        }
    }

    #[test]
    fn distinguish_default_from_missing_directory() {
        assert_eq!(directory(&["run".into()]), Some((".".into(), 1..1)));
        for option in ["-d", "--dir", "--dir=", "-d="] {
            assert!(directory(&["run".into(), option.into()]).is_none());
        }
    }
}
