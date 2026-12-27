//! Pins the compiler error messages from section 2.16 of the design doc so upgrades can't
//! quietly make them worse.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn compile_snippet(name: &str, body: &str) -> String {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir.parent().unwrap().parent().unwrap();
    let (dep_dirs, core_lib) = locate_artifacts(workspace_root);

    let src =
        format!("use reactive_quest_core::prelude::*;\nfn check() -> impl View {{\n{body}\n}}\n");
    let tmp = env::temp_dir().join(format!("rq_diag_{name}_{}.rs", std::process::id()));
    let out = env::temp_dir().join(format!("rq_diag_{name}_{}.rmeta", std::process::id()));
    fs::write(&tmp, src).unwrap();

    let mut cmd = Command::new("rustc");
    cmd.arg("--edition=2024").arg("--crate-type=lib").arg("--emit=metadata").arg("-o").arg(&out);
    for dir in &dep_dirs {
        cmd.arg("-L").arg(format!("dependency={}", dir.display()));
    }
    cmd.arg("--extern").arg(format!("reactive_quest_core={}", core_lib.display())).arg(&tmp);

    let output = cmd.output().expect("rustc must run");
    let _ = fs::remove_file(&tmp);
    let _ = fs::remove_file(&out);
    assert!(!output.status.success(), "snippet `{name}` unexpectedly compiled!");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn locate_artifacts(workspace_root: &Path) -> (Vec<PathBuf>, PathBuf) {
    let mut dep_dirs = Vec::new();
    let mut core_libs = Vec::new();

    // Find the target profile directory (e.g. `target/debug` or `target/release`) from the test
    // binary's path, falling back to `<workspace>/target/debug`.
    let exe = env::current_exe().unwrap();
    let profile_dir = exe
        .ancestors()
        .find(|p| p.join("build").is_dir() || p.join("deps").is_dir())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| workspace_root.join("target/debug"));

    // Classic Cargo layout (`target/<profile>/deps`).
    let deps = profile_dir.join("deps");
    if deps.is_dir() {
        collect_core_libs(&deps, &mut core_libs);
        dep_dirs.push(deps);
    }

    // Nightly Cargo build-dir layout (`target/<profile>/build/<pkg>/<hash>/out`).
    let build = profile_dir.join("build");
    if let Ok(pkgs) = fs::read_dir(&build) {
        for pkg in pkgs.flatten() {
            if let Ok(hashes) = fs::read_dir(pkg.path()) {
                for hash in hashes.flatten() {
                    let out = hash.path().join("out");
                    if out.is_dir() {
                        collect_core_libs(&out, &mut core_libs);
                        dep_dirs.push(out);
                    }
                }
            }
        }
    }

    // Prefer `.rlib`, then `.rmeta`, picking the most recently modified artifact.
    core_libs.sort_by_key(|p| {
        let is_rlib = p.extension().is_some_and(|e| e == "rlib");
        let mtime = p.metadata().and_then(|m| m.modified()).ok();
        (is_rlib, mtime)
    });
    let core_lib = core_libs.pop().expect("could not locate libreactive_quest_core artifact");
    (dep_dirs, core_lib)
}

fn collect_core_libs(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            if s.starts_with("libreactive_quest_core-")
                && (s.ends_with(".rlib") || s.ends_with(".rmeta"))
            {
                out.push(entry.path());
            }
        }
    }
}

#[test]
fn misspelled_property_suggests_the_real_name() {
    let err = compile_snippet("misspelled", r#"ui! { Label("Hi", fontsize: 9) }"#);
    assert!(
        err.contains("no method named `fontsize` found for struct") && err.contains("Label"),
        "unexpected error:\n{err}"
    );
    assert!(err.contains("`font_size`"), "expected `font_size` suggestion:\n{err}");
}

#[test]
fn mutating_a_plain_variable_explains_to_use_a_signal() {
    let err = compile_snippet(
        "plain_var",
        r#"
        let clicks = 0;
        ui! { Button("+1", on_click: || clicks += 1) }
        "#,
    );
    assert!(
        err.contains("is not a signal, so changing it here would never update the UI"),
        "unexpected error:\n{err}"
    );
    assert!(err.contains("changed here"), "expected label `changed here`:\n{err}");
    assert!(err.contains("make it a signal"), "expected signal note:\n{err}");
}

#[test]
fn wrong_signal_type_names_both_types() {
    let err = compile_snippet(
        "wrong_type",
        r#"
        let on = signal(true);
        ui! { Label("Hi", font_size: on) }
        "#,
    );
    assert!(
        err.contains("`Signal<bool>` does not fit a property of type `f32`"),
        "unexpected error:\n{err}"
    );
    assert!(
        err.contains("expected `f32`, or a signal or closure that gives one"),
        "expected helpful label:\n{err}"
    );
}
