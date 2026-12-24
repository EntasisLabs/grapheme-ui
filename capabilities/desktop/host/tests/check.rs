//! Runs the built host the way the grapheme CLI does, with `--check`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn capability_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn check(project_root: &Path, extra: &[&str]) -> Output {
    let context = serde_json::json!({
        "command": "desktop",
        "project_root": project_root,
        "config": {},
        "cli_args": extra,
        "grants": ["exec.native"],
    });
    Command::new(env!("CARGO_BIN_EXE_grapheme-desktop"))
        .arg("--check")
        .args(extra)
        .env("GRAPHEME_MOUNT_CONTEXT", context.to_string())
        .output()
        .expect("spawn host")
}

#[test]
fn every_declared_template_mounts() {
    let manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(capability_dir().join("capability.json")).unwrap(),
    )
    .unwrap();
    let templates = manifest["templates"].as_array().unwrap();
    assert!(!templates.is_empty());
    for template in templates {
        let dir = capability_dir().join(template["dir"].as_str().unwrap());
        assert!(dir.join("grapheme.toml").is_file(), "{template}");
        let out = check(&dir, &[]);
        assert!(
            out.status.success(),
            "{template}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(String::from_utf8_lossy(&out.stdout).starts_with("ok: "));
    }
}

#[test]
fn a_compile_error_fails_with_the_file_and_line() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(
        dir.join("broken.gr"),
        "state S { n: Int = 0 }\nview V on S { Nope(label: \"x\") }\nglyph G on S { V }\n",
    )
    .unwrap();
    let out = check(dir, &["--main", "broken.gr"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(
        stderr.contains("broken.gr:2") && stderr.contains("Nope"),
        "{stderr}"
    );
}
