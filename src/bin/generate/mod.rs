//! Generate a temporary workspace for a single `ctverify/driver.rs`.

use std::{
    env,
    ffi::OsString,
    fs, io,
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
    let mut backend = Command::new("cargo-checkct");
    if !args.first().is_some_and(|arg| arg == "run")
        || args.iter().any(|arg| arg == "--help" || arg == "-h")
    {
        return backend.args(args).status();
    }

    let Some((dir, range)) = directory(&args) else {
        return backend.args(args).status();
    };
    let checks = dir.join("ctverify");
    if dir.join("checkct/Cargo.toml").try_exists()? || !checks.join("driver.rs").try_exists()? {
        return backend.args(args).status();
    }

    // Only the generated sources and lockfile are temporary. Keep compiled
    // artifacts between runs, including the target-specific builds of core.
    let target = checks.join("target");
    fs::create_dir_all(&target)?;
    if env::var_os("CARGO_TARGET_DIR").is_none() {
        backend.env("CARGO_TARGET_DIR", target.canonicalize()?);
    }

    // Never run init on an existing directory, even after an interrupted run.
    let root = target.join(format!("ctverify-{}", process::id()));
    fs::create_dir(&root)?;
    let workspace = Workspace(root);
    generate(&workspace.0, &dir, &checks)?;
    args.splice(
        range,
        ["--dir".into(), workspace.0.clone().into_os_string()],
    );
    backend.args(args).status()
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

fn generate(root: &Path, library: &Path, checks: &Path) -> io::Result<()> {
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
        .status()?;
    if !status.success() {
        return Err(io::Error::other("cargo-checkct init failed"));
    }

    let generated = root.join("checkct");
    // Inherit explicit settings from the parent instead of merging two target lists.
    for (file, legacy) in [
        (".cargo/config.toml", ".cargo/config"),
        ("rust-toolchain.toml", "rust-toolchain"),
    ] {
        if checks.join(file).try_exists()? || checks.join(legacy).try_exists()? {
            fs::remove_file(generated.join(file))?;
        }
    }

    let driver = generated.join("driver");
    fs::copy(checks.join("driver.rs"), driver.join("src/driver.rs"))?;
    if checks.join("driver").is_dir() {
        copy_modules(&checks.join("driver"), &driver.join("src/driver"))?;
    }

    // Resolve dependencies with the same Cargo config and toolchain as the build.
    let status = Command::new("cargo")
        .current_dir(&driver)
        .env_remove("RUSTUP_TOOLCHAIN")
        .args(["add", "--quiet", "--path"])
        .arg(library.canonicalize()?)
        .status()?;
    if !status.success() {
        return Err(io::Error::other("could not add the library under test"));
    }
    Ok(())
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
