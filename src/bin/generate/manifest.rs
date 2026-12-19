//! Render each driver manifest from the original cargo-checkct template.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};
use toml::{Table, Value};

pub(super) struct Manifest {
    template: Table,
    package: String,
    workspace: PathBuf,
}

fn read(path: &Path) -> io::Result<Table> {
    fs::read_to_string(path)?.parse().map_err(io::Error::other)
}

fn path_value(path: &Path) -> io::Result<Value> {
    path.to_str()
        .map(Value::from)
        .ok_or_else(|| io::Error::other("expected a UTF-8 dependency path"))
}

impl Manifest {
    pub fn load(library: &Path, generated: &Path) -> io::Result<Self> {
        let manifest = read(&library.join("Cargo.toml"))?;
        let package = manifest
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("expected a library package name"))?;

        // Ask Cargo about nested members and explicit package.workspace paths.
        let location = Command::new("cargo")
            .current_dir(library)
            .args(["locate-project", "--workspace", "--message-format=plain"])
            .output()?;
        if !location.status.success() {
            return Err(io::Error::other(
                String::from_utf8_lossy(&location.stderr).into_owned(),
            ));
        }
        let workspace = PathBuf::from(
            String::from_utf8(location.stdout)
                .map_err(io::Error::other)?
                .trim_end(),
        );
        // Keep compatible pins. Cargo can add harness-only packages to this
        // private copy without touching the library's lockfile.
        let lock = workspace.with_file_name("Cargo.lock");
        if lock.try_exists()? {
            fs::copy(lock, generated.join("Cargo.lock"))?;
        }
        Ok(Self {
            template: read(&generated.join("driver/Cargo.toml"))?,
            package: package.to_owned(),
            workspace,
        })
    }

    pub fn render(&self, library: &Path, build: &super::config::Build) -> io::Result<String> {
        let mut manifest = self.template.clone();
        let deps = manifest
            .get_mut("dependencies")
            .and_then(Value::as_table_mut)
            .ok_or_else(|| io::Error::other("expected driver dependencies"))?;
        let mut dep = Table::new();
        dep.insert("path".into(), path_value(library)?);
        dep.insert("default-features".into(), build.default_features.into());
        dep.insert("features".into(), build.features.clone().into());
        if deps.insert(self.package.clone(), dep.into()).is_some() {
            return Err(io::Error::other(format!(
                "duplicate driver dependency: {}",
                self.package
            )));
        }

        if !build.workspace_dependencies.is_empty() {
            let root = read(&self.workspace)?;
            let workspace = root.get("workspace").and_then(|v| v.get("dependencies"));
            for name in &build.workspace_dependencies {
                let mut dep = workspace
                    .and_then(|v| v.get(name))
                    .cloned()
                    .ok_or_else(|| {
                        io::Error::other(format!("missing workspace dependency: {name}"))
                    })?;
                if let Some(path) = dep.get_mut("path") {
                    let relative = path
                        .as_str()
                        .ok_or_else(|| io::Error::other("expected dependency path"))?;
                    *path = path_value(&self.workspace.with_file_name(relative))?;
                }
                if deps.insert(name.clone(), dep).is_some() {
                    return Err(io::Error::other(format!(
                        "duplicate driver dependency: {name}"
                    )));
                }
            }
        }
        toml::to_string(&manifest).map_err(io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::{Driver, Workspace, config};

    #[test]
    fn generate_from_a_workspace_member_without_editing_its_lockfile() {
        let root = std::env::temp_dir().join(format!("ctverify-member-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let root = Workspace(root.canonicalize().unwrap());
        let library = root.0.join("member");
        let checks = library.join("ctverify");
        let generated = checks.join("target/checkct");
        let driver = generated.join("driver");
        fs::create_dir_all(driver.join("src")).unwrap();
        fs::write(
            root.0.join("Cargo.toml"),
            r#"
            [workspace]
            members = ["member"]
            resolver = "3"
            [workspace.dependencies]
            helper = { path = "local", default-features = false, features = ["alloc"] }
            other = "1"
        "#,
        )
        .unwrap();
        fs::write(root.0.join("Cargo.lock"), "version = 4\n").unwrap();
        fs::write(
            library.join("Cargo.toml"),
            "[package]\nname = 'member'\nversion = '0.1.0'\n[lib]\npath = 'lib.rs'\n",
        )
        .unwrap();
        fs::write(
            driver.join("Cargo.toml"),
            "[dependencies]\nctverify = { path = '../..' }",
        )
        .unwrap();
        fs::write(driver.join("src/main.rs"), "mod driver;").unwrap();
        fs::write(checks.join("driver.rs"), "").unwrap();
        fs::write(checks.join("prelude.rs"), "mod local;").unwrap();
        fs::write(checks.join("build.rs"), "fn main() {}").unwrap();

        let builds = config::parse(
            r#"
            [build.custom]
            default-features = false
            features = ["special"]
            workspace-dependencies = ["helper", "other"]
            [build.normal]
        "#,
            None,
        )
        .unwrap();
        let project = Driver::new(generated.clone(), &library).unwrap();
        let deps = |build| {
            project.select(build).unwrap();
            read(&driver.join("Cargo.toml"))
                .unwrap()
                .remove("dependencies")
                .unwrap()
        };
        let custom = deps(&builds[0]);
        assert_eq!(custom["member"]["features"], Value::from(vec!["special"]));
        assert_eq!(custom["member"]["default-features"], false.into());
        assert_eq!(
            custom["helper"]["path"],
            path_value(&root.0.join("local")).unwrap()
        );
        assert_eq!(custom["helper"]["features"], Value::from(vec!["alloc"]));
        assert_eq!(custom["other"].as_str(), Some("1"));
        let normal = deps(&builds[1]);
        assert_eq!(normal["member"]["features"], Value::Array(vec![]));
        assert!(normal.get("helper").is_none());
        assert_eq!(
            fs::read_to_string(driver.join("build.rs")).unwrap(),
            "fn main() {}"
        );
        assert_eq!(
            fs::read_to_string(driver.join("src/main.rs"))
                .unwrap()
                .matches("prelude.rs")
                .count(),
            1
        );
        assert_eq!(
            fs::read_to_string(generated.join("Cargo.lock")).unwrap(),
            "version = 4\n"
        );
        fs::write(generated.join("Cargo.lock"), "changed").unwrap();
        assert_eq!(
            fs::read_to_string(root.0.join("Cargo.lock")).unwrap(),
            "version = 4\n"
        );
    }
}
