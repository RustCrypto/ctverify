//! Compare per-instruction execution counts with public inputs held fixed.

mod profile;

use std::{fs, io, path::Path, process::Command};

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
    for name in probes(&tests)? {
        eprintln!("ctverify: Callgrind {name}");
        let mut reference = None;
        for seed in [0, 1, u64::MAX, 0x5555_aaaa_5555_aaaa] {
            let output = Command::new("valgrind")
                .current_dir(release)
                .args([
                    "--quiet",
                    "--tool=callgrind",
                    "--dump-instr=yes",
                    "--dump-line=no",
                    "--compress-pos=no",
                    "--compress-strings=no",
                    "--collect-atstart=no",
                    "--toggle-collect=__ctverify_measure",
                    "--callgrind-out-file=callgrind.out",
                ])
                .arg(&binary)
                .args(["--exact", name, "--test-threads=1", "--quiet"])
                .env("CTVERIFY_SEED", seed.to_string())
                .output()?;
            if !output.status.success() {
                return Err(io::Error::other(format!(
                    "Callgrind failed for {name} ({}): {}{}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr),
                    String::from_utf8_lossy(&output.stdout)
                )));
            }
            let counts = profile::profile(&file, &binary)?;
            fs::remove_file(&file)?;
            if let Some(expected) = &reference {
                if expected != &counts {
                    return Err(io::Error::other(format!(
                        "{name}: instruction counts differ between seeds 0 and {seed}"
                    )));
                }
            } else {
                reference = Some(counts);
            }
        }
    }
    Ok(())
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
