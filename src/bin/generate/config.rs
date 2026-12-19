//! Standalone driver settings. Keep Cargo's linker and build-std defaults.

use std::{collections::BTreeMap, fs, io, path::Path};
use toml::{Table, Value};

#[derive(Clone, Default)]
pub(super) struct Build {
    pub name: String,
    pub driver: String,
    pub default_features: bool,
    pub features: Vec<String>,
    pub workspace_dependencies: Vec<String>,
    pub targets: Option<Vec<String>>,
    pub opt_levels: Vec<Option<String>>,
    pub overflow_checks: Vec<Option<bool>>,
    driver_opt_level: Option<Value>,
    cargo_config: Table,
    alloc: bool,
    rustflags: Vec<String>,
    flags: BTreeMap<String, Vec<String>>,
}

fn invalid(msg: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg.to_string())
}

#[derive(Default)]
pub(super) struct Config {
    pub backends: Vec<String>,
    builds: Vec<Build>,
}

pub(super) fn load(checks: &Path, selected: Option<&str>) -> io::Result<Vec<Build>> {
    Ok(read(checks, selected)?.builds)
}

pub(super) fn read(checks: &Path, selected: Option<&str>) -> io::Result<Config> {
    let path = checks.join("config.toml");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound && selected.is_none() => {
            return Ok(Config::default());
        }
        Err(e) => return Err(io::Error::new(e.kind(), format!("{}: {e}", path.display()))),
    };
    parse_config(&text, selected).map_err(|e| invalid(format!("{}: {e}", path.display())))
}

/// Cargo reads parent configs automatically. Keep an existing full override
/// intact, but allow a local `[patch]` to coexist with the backend defaults.
pub(super) fn prepare(checks: &Path, generated: &Path, builds: &mut [Build]) -> io::Result<()> {
    let path = generated.join(".cargo/config.toml");
    for file in [".cargo/config", ".cargo/config.toml"] {
        let local = checks.join(file);
        if !local.try_exists()? {
            continue;
        }
        if builds.is_empty() {
            fs::remove_file(path)?;
            return Ok(());
        }
        let cargo = fs::read_to_string(&local)?
            .parse::<Table>()
            .map_err(invalid)?;
        if cargo.get("build").and_then(|v| v.get("target")).is_some() {
            if builds.iter().any(|b| {
                b.targets.is_some() || !b.flags.is_empty() || !b.rustflags.is_empty() || b.alloc
            }) {
                return Err(invalid(format!(
                    "move build.target from {} to targets in ctverify/config.toml",
                    local.display()
                )));
            }
            fs::remove_file(path)?;
            return Ok(());
        }
    }
    if builds.is_empty() {
        return Ok(());
    }
    let template = fs::read_to_string(path)?
        .parse::<Table>()
        .map_err(invalid)?;
    for build in builds {
        build.cargo_config = build.render(&template)?;
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn parse(text: &str, selected: Option<&str>) -> io::Result<Vec<Build>> {
    Ok(parse_config(text, selected)?.builds)
}

fn parse_config(text: &str, selected: Option<&str>) -> io::Result<Config> {
    let mut root = text.parse::<Table>().map_err(invalid)?;
    let backends = match root.remove("default") {
        Some(value) => value.try_into::<Vec<String>>().map_err(invalid)?,
        None => Vec::new(),
    };
    for (i, backend) in backends.iter().enumerate() {
        if !matches!(backend.as_str(), "binsec" | "wasmcop" | "callgrind") {
            return Err(invalid(format!("unknown default backend {backend:?}")));
        }
        if backends[..i].contains(backend) {
            return Err(invalid(format!("duplicate default backend {backend:?}")));
        }
    }

    let named = root.remove("build");
    let mut defaults = Build::baseline();
    defaults.apply(root)?;

    // With named builds the root is only a set of defaults, never an extra run.
    let mut builds = Vec::new();
    match named {
        None => builds.push(defaults),
        Some(Value::Table(table)) if !table.is_empty() => {
            for (name, value) in table {
                if name.is_empty()
                    || name.starts_with('-')
                    || !name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
                {
                    return Err(invalid(format!("invalid build name {name:?}")));
                }
                let Value::Table(settings) = value else {
                    return Err(invalid(format!("expected a [build.{name}] table")));
                };
                let mut build = defaults.clone();
                build
                    .apply(settings)
                    .map_err(|e| invalid(format!("build.{name}: {e}")))?;
                build.name = name;
                builds.push(build);
            }
        }
        _ => return Err(invalid("expected at least one [build.NAME] table")),
    }
    if let Some(name) = selected {
        builds.retain(|b| b.name == name);
        if builds.is_empty() {
            return Err(invalid(format!("unknown build {name:?}")));
        }
    }
    Ok(Config { backends, builds })
}

fn opt_level(value: &Value) -> Option<String> {
    match value {
        Value::Integer(n @ 0..=3) => Some(n.to_string()),
        Value::String(s) if s == "s" || s == "z" => Some(s.clone()),
        _ => None,
    }
}

/// Accept one value or a nonempty list, preserving the requested order.
fn choices<T: PartialEq>(
    key: &str,
    value: Value,
    parse: impl Fn(Value) -> Option<T>,
) -> io::Result<Vec<Option<T>>> {
    let values = match value {
        Value::Array(values) if values.is_empty() => return Err(invalid(format!("empty {key}"))),
        Value::Array(values) => values,
        v => vec![v],
    };
    let mut result = Vec::new();
    for value in values {
        let choice = parse(value);
        if choice.is_none() {
            return Err(invalid(format!("invalid {key}")));
        }
        if result.contains(&choice) {
            return Err(invalid(format!("duplicate {key}")));
        }
        result.push(choice);
    }
    Ok(result)
}

impl Build {
    pub fn baseline() -> Self {
        // An omitted profile setting runs once with Cargo's inherited value.
        Self {
            name: "default".into(),
            driver: "driver.rs".into(),
            default_features: true,
            opt_levels: vec![None],
            overflow_checks: vec![None],
            ..Self::default()
        }
    }

    /// Apply the package override to the selected driver only. Sampling
    /// backends start from an empty table without BINSEC's linker settings.
    pub fn cargo_config(&self) -> io::Result<String> {
        let mut config = self.cargo_config.clone();
        if let Some(level) = &self.driver_opt_level {
            let release = table(table(&mut config, "profile")?, "release")?;
            let driver = table(table(release, "package")?, "driver")?;
            driver.insert("opt-level".into(), level.clone());
        }
        toml::to_string(&config).map_err(invalid)
    }

    /// Sampled backends select their own target. Never pass an unrelated
    /// target's flags to its compiler or to host build scripts.
    pub fn flags_for(&self, target: &str) -> Vec<String> {
        let mut flags = self.rustflags.clone();
        if let Some(extra) = self.flags.get(target) {
            flags.extend_from_slice(extra);
        }
        flags
    }

    fn apply(&mut self, mut settings: Table) -> io::Result<()> {
        // Narrow inherited flags before adding this build's own target settings.
        if let Some(value) = settings.remove("targets") {
            let targets = value.try_into::<Vec<String>>().map_err(invalid)?;
            if targets.is_empty()
                || targets
                    .iter()
                    .enumerate()
                    .any(|(i, t)| t.is_empty() || t.trim() != t || targets[..i].contains(t))
            {
                return Err(invalid("expected a nonempty list of distinct targets"));
            }
            self.flags.retain(|t, _| targets.contains(t));
            self.targets = Some(targets);
        }
        for (key, value) in settings {
            match key.as_str() {
                "driver" => {
                    let name = value
                        .as_str()
                        .ok_or_else(|| invalid("expected a driver filename"))?;
                    // All drivers live beside config.toml and share the driver/ modules.
                    if name.contains(['/', '\\', ':'])
                        || Path::new(name).extension().is_none_or(|ext| ext != "rs")
                    {
                        return Err(invalid("expected a .rs filename in the ctverify directory"));
                    }
                    self.driver = name.into();
                }
                "default-features" => {
                    self.default_features = value
                        .as_bool()
                        .ok_or_else(|| invalid("expected a boolean for default-features"))?;
                }
                "features" => self.features = value.try_into().map_err(invalid)?,
                "workspace-dependencies" => {
                    self.workspace_dependencies = value.try_into().map_err(invalid)?;
                }
                "alloc" => {
                    self.alloc = value
                        .as_bool()
                        .ok_or_else(|| invalid("expected a boolean for alloc"))?;
                }
                "rustflags" => self.rustflags = value.try_into().map_err(invalid)?,
                "driver-opt-level" => {
                    opt_level(&value).ok_or_else(|| invalid("invalid driver-opt-level"))?;
                    self.driver_opt_level = Some(value);
                }
                "opt-level" => {
                    self.opt_levels = choices(&key, value, |v| opt_level(&v))?;
                }
                "overflow-checks" => {
                    self.overflow_checks = if value.as_str() == Some("both") {
                        vec![Some(false), Some(true)]
                    } else {
                        choices(&key, value, |v| v.as_bool())?
                    };
                }
                "target" => {
                    let Value::Table(targets) = value else {
                        return Err(invalid("expected target.TRIPLE.rustflags"));
                    };
                    for (triple, entry) in targets {
                        let Value::Table(mut table) = entry else {
                            return Err(invalid(format!("expected target.{triple}.rustflags")));
                        };
                        let flags = table
                            .remove("rustflags")
                            .ok_or_else(|| invalid(format!("missing target.{triple}.rustflags")))?;
                        if !table.is_empty() {
                            return Err(invalid(format!(
                                "only target.{triple}.rustflags is supported"
                            )));
                        }
                        self.flags
                            .entry(triple)
                            .or_default()
                            .extend(flags.try_into::<Vec<String>>().map_err(invalid)?);
                    }
                }
                _ => return Err(invalid(format!("unknown setting {key:?}"))),
            }
        }
        Ok(())
    }

    /// Render each build from the same unmodified template. Cargo concatenates
    /// arrays in nested configs, so replace build.target in the template itself.
    fn render(&self, template: &Table) -> io::Result<Table> {
        let mut config = template.clone();
        let build = table(&mut config, "build")?;
        if let Some(targets) = &self.targets {
            build.insert("target".into(), Value::from(targets.clone()));
        }
        let active = match build.get("target") {
            Some(Value::String(t)) => vec![t.clone()],
            Some(v) => v.clone().try_into::<Vec<String>>().map_err(invalid)?,
            None => vec![],
        };
        if self.alloc {
            let crates = table(&mut config, "unstable")?
                .get_mut("build-std")
                .and_then(Value::as_array_mut)
                .ok_or_else(|| invalid("expected an unstable.build-std array"))?;
            if !crates.iter().any(|v| v.as_str() == Some("alloc")) {
                crates.push(Value::from("alloc"));
            }
        }
        for triple in self.flags.keys() {
            if !active.contains(triple) {
                return Err(invalid(format!(
                    "rustflags for unselected target {triple:?}"
                )));
            }
        }
        for triple in active {
            let flags = self.flags_for(&triple);
            if flags.is_empty() {
                continue;
            }
            let target = table(table(&mut config, "target")?, &triple)?;
            let args = target
                .entry("rustflags")
                .or_insert_with(|| Value::Array(vec![]));
            args.as_array_mut()
                .ok_or_else(|| invalid("expected a rustflags array"))?
                .extend(flags.into_iter().map(Value::String));
        }
        Ok(config)
    }
}

fn table<'a>(parent: &'a mut Table, key: &str) -> io::Result<&'a mut Table> {
    parent
        .entry(key)
        .or_insert_with(|| Value::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| invalid(format!("expected table {key}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_driver_and_override_only_its_profile() {
        let text = r#"
            default-features = false
            opt-level = 3
            [build.release]
            [build.caller]
            driver = "caller.rs"
            driver-opt-level = 0
            default-features = true
        "#;
        let caller = parse(text, Some("caller")).unwrap().remove(0);
        assert_eq!(caller.driver, "caller.rs");
        assert!(caller.default_features);
        assert_eq!(caller.opt_levels, [Some("3".into())]);
        let config = caller.cargo_config().unwrap().parse::<Table>().unwrap();
        assert_eq!(
            config["profile"]["release"]["package"]["driver"]["opt-level"].as_integer(),
            Some(0)
        );

        let release = parse(text, Some("release")).unwrap().remove(0);
        assert_eq!(release.driver, "driver.rs");
        assert!(!release.default_features);
        assert!(release.cargo_config().unwrap().is_empty());
    }

    #[test]
    fn both_runs_unchecked_then_checked() {
        let text = r#"
            overflow-checks = "both"
            [build.baseline]
            [build.reversed]
            overflow-checks = [true, false]
        "#;
        let baseline = parse(text, Some("baseline")).unwrap().remove(0);
        assert_eq!(baseline.overflow_checks, [Some(false), Some(true)]);
        let reversed = parse(text, Some("reversed")).unwrap().remove(0);
        assert_eq!(reversed.overflow_checks, [Some(true), Some(false)]);
    }

    #[test]
    fn inherit_and_override_profiles() {
        let text = r#"
            opt-level = [0, 1, 2, 3, "s", "z"]
            overflow-checks = [false, true]
            [build.baseline]
            [build.small]
            opt-level = "z"
            overflow-checks = false
        "#;
        assert_eq!(parse(text, None).unwrap().len(), 2);
        let builds = parse(text, Some("baseline")).unwrap();
        assert_eq!(builds.len(), 1);
        let levels = builds[0].opt_levels.iter().flatten().collect::<Vec<_>>();
        assert_eq!(levels, ["0", "1", "2", "3", "s", "z"]);
        assert_eq!(builds[0].overflow_checks, [Some(false), Some(true)]);

        let small = parse(text, Some("small")).unwrap().remove(0);
        assert_eq!(small.opt_levels, [Some("z".into())]);
        assert_eq!(small.overflow_checks, [Some(false)]);
        assert!(parse(text, Some("missing")).is_err());
    }

    #[test]
    fn isolate_target_flags_and_preserve_the_template() {
        let template = r#"
            build.target = ["x86", "arm"]
            target.x86.rustflags = ["-C", "linker=rust-lld"]
            unstable.build-std = ["core"]
        "#
        .parse::<Table>()
        .unwrap();
        let text = r#"
            target.x86.rustflags = ["-C", "relocation-model=static"]
            [build.simd]
            targets = ["x86"]
            target.x86.rustflags = ["-C", "target-feature=+avx2"]
            [build.arm]
            targets = ["arm"]
        "#;
        let render = |name| {
            parse(text, Some(name)).unwrap()[0]
                .render(&template)
                .unwrap()
        };
        let simd = render("simd");
        assert_eq!(simd["build"]["target"], Value::from(vec!["x86"]));
        assert_eq!(simd["unstable"], template["unstable"]);
        assert_eq!(
            simd["target"]["x86"]["rustflags"],
            Value::from(vec![
                "-C",
                "linker=rust-lld",
                "-C",
                "relocation-model=static",
                "-C",
                "target-feature=+avx2"
            ])
        );
        assert_eq!(render("arm")["target"], template["target"]);

        let default = parse("", None).unwrap().remove(0);
        assert_eq!(default.opt_levels, [None]);
        assert_eq!(default.overflow_checks, [None]);
        assert_eq!(default.render(&template).unwrap(), template);
        let bad = parse("target.unknown.rustflags = ['-C']", None).unwrap();
        assert!(bad[0].render(&template).is_err());
    }

    #[test]
    fn common_flags_reach_native_and_sampled_builds() {
        let template = r#"
            build.target = ["x86", "arm"]
            unstable.build-std = ["core", "panic_abort"]
            target.x86.rustflags = ["-C", "linker=rust-lld"]
        "#
        .parse::<Table>()
        .unwrap();
        let builds = parse(
            r#"
            alloc = true
            rustflags = ["--cfg", "example"]
            target.arm.rustflags = ["-C", "target-feature=+neon"]
            [build.full]
            [build.minimal]
            alloc = false
            rustflags = []
        "#,
            None,
        )
        .unwrap();
        let native = builds[0].render(&template).unwrap();
        assert_eq!(
            native["unstable"]["build-std"],
            Value::from(vec!["core", "panic_abort", "alloc"])
        );
        assert_eq!(
            native["target"]["x86"]["rustflags"],
            Value::from(vec!["-C", "linker=rust-lld", "--cfg", "example"])
        );
        assert_eq!(
            native["target"]["arm"]["rustflags"],
            Value::from(vec!["--cfg", "example", "-C", "target-feature=+neon"])
        );
        assert_eq!(
            builds[0].flags_for("wasm32-unknown-unknown"),
            ["--cfg", "example"]
        );
        assert!(builds[0].cargo_config().unwrap().is_empty());
        assert_eq!(
            builds[1].render(&template).unwrap()["unstable"],
            template["unstable"]
        );
        assert!(builds[1].flags_for("wasm32-unknown-unknown").is_empty());
    }

    #[test]
    fn reject_invalid_settings_instead_of_skipping_checks() {
        for text in [
            "default = 'binsec'",
            "default = ['run']",
            "default = ['binsec', 'init']",
            "default = ['wasmcop', 'wasmcop']",
            "build.baseline.default = ['binsec']",
            "target-list = ['arm']",
            "targets = []",
            "targets = ['a', 'a']",
            "driver = '../driver.rs'",
            "driver = '/driver.rs'",
            "driver = 'C:\\driver.rs'",
            "driver = 'config.toml'",
            "default-features = 'false'",
            "features = 'test'",
            "workspace-dependencies = [42]",
            "alloc = 'true'",
            "rustflags = '--cfg example'",
            "driver-opt-level = [0, 3]",
            "driver-opt-level = 4",
            "opt-level = 4",
            "opt-level = 'fast'",
            "opt-level = [0, 0]",
            "overflow-checks = 'false'",
            "overflow-checks = ['both']",
            "overflow-checks = []",
            "overflow-checks = [true, true]",
            "[build]",
            "[build.-bad]",
            "build.a.opt_level = 0",
            "target.arm.rustflags = 'a'",
            "target.arm.flags = ['a']",
        ] {
            assert!(parse(text, None).is_err(), "{text}");
        }
    }
}
