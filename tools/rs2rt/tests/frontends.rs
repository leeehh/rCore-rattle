//! Real front ends. No AnTT proof is implied by MIR emission.
use std::process::Command;
use tempfile::tempdir;

fn run(cmd: &mut Command) {
    let result = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(
        result.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
#[ignore = "requires rattle and rustc on PATH"]
fn shared_module_compiles_both_ways() {
    let temp = tempdir().unwrap();
    let out = temp.path().join("src");
    let mir = temp.path().join("shared.mir");
    run(Command::new("rustc")
        .args([
            "--crate-type=lib",
            "--edition=2021",
            "--emit=metadata",
            "--crate-name",
            "shared",
            "fixtures/shared/lib.rs",
            "--out-dir",
        ])
        .arg(temp.path()));
    run(Command::new(env!("CARGO_BIN_EXE_rs2rt"))
        .args(["fixtures/shared", "--out-dir"])
        .arg(&out));
    run(Command::new("rattle")
        .args(["mir", "--crate-name", "shared", "--output"])
        .arg(&mir)
        .arg(out.join("lib.rt")));
    assert!(mir.metadata().unwrap().len() > 0);
}
