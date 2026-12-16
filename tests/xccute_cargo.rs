//! The gate's `cargo locate-project` and the oracle's `cargo check` run as declared lines through xccute's executor
//! (`code_passenger::lines::run_cargo`), and give what the plain `std::process::Command` calls they replace gave: the
//! same words, the same workspace root, the same `Output` (status and stdout bytes), the same verdict.

use code_passenger::gate::workspace_root;
use code_passenger::lines::{cargo_check, cargo_locate_workspace, run_cargo};
use code_passenger::oracle::CargoOracle;
use klepto::{parse_cargo_json, CheckJob};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use xccute_contract::CompositeShellCommand;

/// A workspace of two packages: `good` compiles, `bad` does not (a `u32` where a `String` is wanted).
fn fixture() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let put = |p: &str, t: &str| {
        let f = root.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, t).unwrap();
    };
    put("Cargo.toml", "[workspace]\nmembers = [\"good\", \"bad\"]\nresolver = \"2\"\n");
    put("good/Cargo.toml", "[package]\nname = \"good\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    put("good/src/lib.rs", "pub fn one() -> u32 {\n    1\n}\n");
    put("bad/Cargo.toml", "[package]\nname = \"bad\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    put("bad/src/lib.rs", "pub fn name() -> String {\n    1u32\n}\n");
    (dir, root)
}

/// The words the old calls passed.
fn old_output(args: &[OsString], dir: &Path, env: &[(OsString, OsString)]) -> std::process::Output {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    std::process::Command::new(cargo).args(args).current_dir(dir).envs(env.iter().map(|(k, v)| (k, v))).output().unwrap()
}

/// The gate's rule O1 line is `cargo locate-project --workspace --message-format plain`, and the workspace root it
/// gives for the root, a member and a folder with no workspace is what the plain call gave.
#[test]
fn the_gates_workspace_root_is_unchanged() {
    let line = cargo_locate_workspace();
    let words: Vec<OsString> = ["locate-project", "--workspace", "--message-format", "plain"].iter().map(OsString::from).collect();
    assert_eq!(line.program(), "cargo");
    assert_eq!(line.argv(), words);
    let (_dir, root) = fixture();
    assert_eq!(workspace_root(&root).unwrap(), root);
    assert_eq!(workspace_root(&root.join("good")).unwrap(), root);
    for place in [root.clone(), root.join("good"), root.join("bad/src")] {
        let new = run_cargo(&line, &place, &[]).unwrap();
        let old = old_output(&words, &place, &[]);
        assert_eq!((new.status.code(), &new.stdout), (old.status.code(), &old.stdout), "{}", place.display());
    }
    let nowhere = tempfile::tempdir().unwrap();
    let nowhere = std::fs::canonicalize(nowhere.path()).unwrap();
    let new = run_cargo(&line, &nowhere, &[]).unwrap();
    let old = old_output(&words, &nowhere, &[]);
    assert_eq!((new.status.success(), new.stdout.is_empty()), (old.status.success(), old.stdout.is_empty()));
    assert!(!new.status.success());
}

/// The oracle's `cargo check` through the executor: the same status and stdout bytes as the plain call (the build warm,
/// so both report the same fresh artifacts), the same diagnostics parsed from them, a passing and a failing compile;
/// and the oracle's verdict on each.
#[test]
fn the_oracles_compile_and_verdict_are_unchanged() {
    let (_dir, root) = fixture();
    let target = root.join("target");
    let env = vec![(OsString::from("CARGO_TARGET_DIR"), target.into_os_string())];
    for (package, compiles) in [("good", true), ("bad", false)] {
        let line = cargo_check(&CheckJob { package: package.into(), features: Vec::new(), no_default: false }, true);
        let words = line.argv();
        let _warm = run_cargo(&line, &root, &env).unwrap();
        let old = old_output(&words, &root, &env);
        let new = run_cargo(&line, &root, &env).unwrap();
        assert_eq!(new.status.code(), old.status.code(), "{package}");
        assert_eq!(new.stdout, old.stdout, "{package}: the oracle's parse input");
        let (o, n) = (parse_cargo_json(&String::from_utf8_lossy(&old.stdout)), parse_cargo_json(&String::from_utf8_lossy(&new.stdout)));
        assert_eq!(format!("{o:?}"), format!("{n:?}"));
        assert_eq!(new.status.success(), compiles);
        let verdict = CargoOracle::new(&root).check_edits(&CheckJob { package: package.into(), features: Vec::new(), no_default: false }, &Default::default());
        assert_eq!(verdict.ok, compiles, "{package}: {:?}", verdict.diagnostics);
        if !compiles {
            assert!(verdict.diagnostics.iter().any(|d| d.level == "error" && d.code.as_deref() == Some("E0308")), "{:?}", verdict.diagnostics);
        }
    }
}
