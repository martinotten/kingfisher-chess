//! Tests that the layer Clippy configuration and source checks catch real violations.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use kingfisher_checks::check_clippy_files::check_clippy_files;
use kingfisher_checks::check_sources::check_sources;

struct LayerCase {
    name: &'static str,
    config: &'static str,
    code: &'static str,
    expected: &'static str,
    absent: Option<&'static str>,
}

const LAYERS: [LayerCase; 13] = [
    LayerCase {
        name: "layer-domain",
        config: "crates/domain/clippy.toml",
        code: "pub fn banned() { let _ = std::fs::read_to_string(\"missing\"); }\n",
        expected: "std::fs::read_to_string",
        absent: None,
    },
    LayerCase {
        name: "layer-domain-thread",
        config: "crates/domain/clippy.toml",
        code: "pub fn banned() { let _ = std::thread::scope(|_| {}); }\n",
        expected: "std::thread::scope",
        absent: None,
    },
    LayerCase {
        name: "layer-domain-clock",
        config: "crates/domain/clippy.toml",
        code: "pub fn banned() { let _ = std::time::SystemTime::now(); }\n",
        expected: "std::time::SystemTime::now",
        absent: None,
    },
    LayerCase {
        name: "layer-app",
        config: "crates/app/clippy.toml",
        code: "pub fn banned() { let _ = std::time::Instant::now(); }\n",
        expected: "std::time::Instant::now",
        absent: None,
    },
    LayerCase {
        name: "layer-app-read",
        config: "crates/app/clippy.toml",
        code: "pub fn banned() { let _ = std::fs::metadata(\"missing\"); }\n",
        expected: "std::fs::metadata",
        absent: None,
    },
    LayerCase {
        name: "layer-ui",
        config: "crates/ui/clippy.toml",
        code: "pub fn banned() { let _ = std::process::Command::new(\"true\"); }\n",
        expected: "std::process::Command::new",
        absent: None,
    },
    LayerCase {
        name: "layer-ui-write",
        config: "crates/ui/clippy.toml",
        code: "pub fn banned() { let _ = std::fs::remove_dir(\"x\"); }\n",
        expected: "std::fs::remove_dir",
        absent: None,
    },
    LayerCase {
        name: "layer-desktop",
        config: "crates/desktop/clippy.toml",
        code: "pub fn banned() { let _ = std::fs::write(\"x\", \"y\"); }\n",
        expected: "std::fs::write",
        absent: None,
    },
    LayerCase {
        name: "layer-engine",
        config: "crates/adapters/engine/clippy.toml",
        code: "pub fn allowed() { let _ = std::process::Command::new(\"true\"); }\n\
pub fn banned() { let _ = std::fs::write(\"x\", \"y\"); }\n",
        expected: "std::fs::write",
        absent: Some("std::process::Command::new"),
    },
    LayerCase {
        name: "layer-duckdb",
        config: "crates/adapters/duckdb/clippy.toml",
        code: "pub fn banned() { let _ = std::process::Command::new(\"true\"); }\n",
        expected: "std::process::Command::new",
        absent: None,
    },
    LayerCase {
        name: "layer-files",
        config: "crates/adapters/files/clippy.toml",
        code: "pub fn allowed() { let _ = std::fs::write(\"x\", \"y\"); }\n\
pub fn banned() { let _ = std::process::Command::new(\"true\"); }\n",
        expected: "std::process::Command::new",
        absent: Some("std::fs::write"),
    },
    LayerCase {
        name: "layer-network",
        config: "crates/adapters/network/clippy.toml",
        code: "pub fn banned() { let _ = std::process::Command::new(\"true\"); }\n",
        expected: "std::process::Command::new",
        absent: None,
    },
    LayerCase {
        name: "layer-sound",
        config: "crates/adapters/sound/clippy.toml",
        code: "pub fn banned() { let _ = std::process::Command::new(\"true\"); }\n",
        expected: "std::process::Command::new",
        absent: None,
    },
];

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn write_file(path: &Path, content: &str) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, content)?;
    Ok(())
}

fn create_layer_workspace(temp: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let mut members = String::new();
    let real_root = workspace_root();
    for layer in &LAYERS {
        members.push_str(&format!("    \"{}\",\n", layer.name));
        let package_dir = temp.join(layer.name);
        let manifest = format!(
            "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            layer.name
        );
        write_file(&package_dir.join("Cargo.toml"), &manifest)?;
        write_file(&package_dir.join("src/lib.rs"), layer.code)?;
        fs::copy(
            real_root.join(layer.config),
            package_dir.join("clippy.toml"),
        )?;
    }
    let workspace = format!("[workspace]\nresolver = \"3\"\nmembers = [\n{members}]\n");
    write_file(&temp.join("Cargo.toml"), &workspace)?;
    Ok(temp.join("target"))
}

fn run_clippy(
    workspace: &Path,
    target: &Path,
    package: &str,
) -> Result<(bool, String), Box<dyn Error>> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .arg("clippy")
        .arg("--offline")
        .arg("--quiet")
        .arg("--manifest-path")
        .arg(workspace.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(target)
        .arg("-p")
        .arg(package)
        .arg("--")
        .arg("-D")
        .arg("warnings")
        .env("CARGO_TERM_COLOR", "never")
        .output()?;
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok((output.status.success(), combined))
}

#[test]
fn layer_clippy_files_enforce_bans_and_allow_own_writes_and_processes() -> Result<(), Box<dyn Error>>
{
    let temp = tempfile::tempdir()?;
    let target = create_layer_workspace(temp.path())?;
    for layer in &LAYERS {
        let (success, output) = run_clippy(temp.path(), &target, layer.name)?;
        assert!(!success, "{} unexpectedly passed:\n{output}", layer.name);
        assert!(
            output.contains(layer.expected),
            "{} did not report {}:\n{output}",
            layer.name,
            layer.expected
        );
        if let Some(absent) = layer.absent {
            assert!(
                !output.contains(absent),
                "{} wrongly reported {absent}:\n{output}",
                layer.name
            );
        }
    }
    Ok(())
}

#[test]
fn the_real_workspace_has_no_source_findings() -> Result<(), Box<dyn Error>> {
    let findings = check_sources(&workspace_root())?;
    assert!(findings.is_empty(), "{findings:#?}");
    Ok(())
}

#[test]
fn the_real_workspace_has_no_clippy_file_findings() -> Result<(), Box<dyn Error>> {
    let findings = check_clippy_files(&workspace_root())?;
    assert!(findings.is_empty(), "{findings:#?}");
    Ok(())
}
