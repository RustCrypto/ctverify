//! Compare per-instruction execution counts with public inputs held fixed.

mod profile;

use super::{Workspace, take_option};
use std::{
    collections::BTreeSet,
    env,
    ffi::OsString,
    fs, io,
    path::Path,
    process::{self, Command, ExitStatus},
};

pub(super) const USAGE: &str =
    "cargo ctverify callgrind --function NAME --cases VAR=A,B,... -- BINARY [ARGS...]";

/// Let Cargo or the caller select the exact test executable. Its arguments
/// after `--` belong to the test harness, including flags like `--help`.
pub(super) fn existing(mut args: Vec<OsString>, separator: usize) -> io::Result<ExitStatus> {
    let command = args.split_off(separator + 1);
    args.pop();
    let usage = || io::Error::new(io::ErrorKind::InvalidInput, USAGE);
    let function = take_option(&mut args, "--function")?.ok_or_else(usage)?;
    let cases = take_option(&mut args, "--cases")?.ok_or_else(usage)?;
    let (key, values) = cases.split_once('=').ok_or_else(usage)?;
    let values: Vec<_> = values.split(',').collect();
    if args.len() != 1
        || key.is_empty()
        || values.len() < 2
        || values
            .iter()
            .enumerate()
            .any(|(i, s)| s.is_empty() || values[..i].contains(s))
    {
        return Err(usage());
    }
    let (path, arguments) = command.split_first().ok_or_else(usage)?;
    let binary = Path::new(path)
        .canonicalize()
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.to_string_lossy())))?;

    let root = env::temp_dir().join(format!("ctverify-callgrind-{}", process::id()));
    fs::create_dir(&root)?;
    let workspace = Workspace(root);
    let file = workspace.0.join("callgrind.out");
    let mut cmd = valgrind(&file, &function, &binary);
    cmd.args(arguments);
    compare(cmd, &file, &binary, &function, key, &values)?;
    Ok(ExitStatus::default())
}

pub(super) fn host(dir: &Path) -> io::Result<String> {
    let output = Command::new("rustc")
        .current_dir(dir)
        .env_remove("RUSTUP_TOOLCHAIN")
        .arg("-vV")
        .output()?;
    let version = String::from_utf8(output.stdout).map_err(io::Error::other)?;
    version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .filter(|host| output.status.success() && !host.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("could not determine rustc host"))
}

fn probes(list: &str) -> io::Result<Vec<&str>> {
    let names: Vec<_> = list
        .lines()
        .filter_map(|s| s.strip_suffix(": test"))
        .filter(|name| {
            name.rsplit("::")
                .next()
                .is_some_and(|s| s.starts_with("__ctverify_probe_"))
        })
        .collect();
    if names.is_empty() {
        return Err(io::Error::other("no Callgrind checks found"));
    }
    Ok(names)
}

pub(super) fn check(release: &Path) -> io::Result<()> {
    let binary = release.join("driver").canonicalize()?;
    let list = Command::new(&binary)
        .args(["--list", "--format", "terse"])
        .output()?;
    if !list.status.success() {
        return Err(io::Error::other("could not list Callgrind checks"));
    }
    let tests = String::from_utf8(list.stdout).map_err(io::Error::other)?;
    let file = release.join("callgrind.out");
    let seeds = [0, 1, u64::MAX, 0x5555_aaaa_5555_aaaa].map(|seed| seed.to_string());
    for name in probes(&tests)? {
        let mut cmd = valgrind(&file, "__ctverify_measure", &binary);
        cmd.current_dir(release)
            .args(["--exact", name, "--test-threads=1", "--quiet"]);
        compare(cmd, &file, &binary, name, "CTVERIFY_SEED", &seeds)?;
    }
    Ok(())
}

fn valgrind(file: &Path, function: &str, binary: &Path) -> Command {
    let mut output = OsString::from("--callgrind-out-file=");
    output.push(file);
    let mut cmd = Command::new("valgrind");
    cmd.args([
        "--quiet",
        "--tool=callgrind",
        "--dump-instr=yes",
        "--dump-line=no",
        "--compress-pos=no",
        "--compress-strings=no",
        "--collect-atstart=no",
    ])
    .arg(format!("--toggle-collect={function}"))
    .arg(output)
    .arg(binary);
    cmd
}

fn compare(
    mut cmd: Command,
    file: &Path,
    binary: &Path,
    name: &str,
    key: &str,
    values: &[impl AsRef<str>],
) -> io::Result<()> {
    eprintln!("ctverify: Callgrind {name}");
    let mut measure = |value: &str| {
        let output = cmd.env(key, value).output()?;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "Callgrind failed for {name} with {key}={value} ({}): {}{}",
                output.status,
                String::from_utf8_lossy(&output.stderr),
                String::from_utf8_lossy(&output.stdout)
            )));
        }
        let counts = profile::profile(file, binary)
            .map_err(|e| io::Error::new(e.kind(), format!("{name} with {key}={value}: {e}")))?;
        fs::remove_file(file)?;
        Ok(counts)
    };

    let first = values[0].as_ref();
    let expected = measure(first)?;
    let mut matched = true;
    for case in &values[1..] {
        let value = case.as_ref();
        let counts = measure(value)?;
        if expected == counts {
            continue;
        }
        matched = false;
        eprintln!("{name}: {key}={first} vs {key}={value}");
        // Include instructions that ran in only one of the two cases.
        let addresses: BTreeSet<_> = counts.keys().chain(expected.keys()).collect();
        for pc in addresses
            .into_iter()
            .filter(|pc| expected.get(pc) != counts.get(pc))
            .take(20)
        {
            let before = expected.get(pc).copied().unwrap_or(0);
            let after = counts.get(pc).copied().unwrap_or(0);
            eprintln!("  {pc:#x}: {before} -> {after}");
        }
    }
    if matched {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{name}: instruction counts differ"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_only_registered_checks() {
        let list = "driver::a::__ctverify_probe_add: test\ndriver::b::__ctverify_probe_add: test\nother: test\n";
        assert_eq!(
            probes(list).unwrap(),
            [
                "driver::a::__ctverify_probe_add",
                "driver::b::__ctverify_probe_add"
            ]
        );
        assert!(probes("other: test").is_err());
    }
}
