use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Command, Output};
use tempfile::tempdir;

const SOURCE: &str = "//@ #![dialect(Rust)]\npub fn id(x: u32) -> u32 { x }\n";
const EXPECTED: &str = "    #![dialect(Rust)]\npub fn id(x: u32) -> u32 { x }\n";

fn invoke(root: &Path, args: &[&str], success: bool) -> Output {
    let out = Command::new(env!("CARGO_BIN_EXE_rs2rt"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.success(), success, "{args:?}: {out:?}");
    out
}

#[test]
fn usage() {
    let dir = tempdir().unwrap();
    let help = invoke(dir.path(), &["--help"], true);
    assert!(String::from_utf8_lossy(&help.stdout).contains("--check"));
    for args in [
        &[][..],
        &["src"],
        &["src", "--out-dir"],
        &["src", "--out-dir", "--check", "--out-dir", "out"],
        &["src", "another", "--out-dir", "out"],
        &["--bogus", "src", "--out-dir", "out"],
    ] {
        assert_eq!(invoke(dir.path(), args, false).status.code(), Some(2));
    }
}

#[test]
fn single_file_and_read_only_check() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let src = root.join("mod.rs");
    let out = root.join("build/src/mod.rt");
    fs::write(&src, SOURCE).unwrap();
    let build = ["mod.rs", "--out-dir", "build/src"];
    let check = ["--check", "--out-dir", "build/src", "mod.rs"];

    invoke(root, &check, false);
    assert!(!root.join("build").exists());
    invoke(root, &build, true);
    assert_eq!(fs::read_to_string(&out).unwrap(), EXPECTED);
    invoke(root, &check, true);

    fs::write(&out, "stale").unwrap();
    invoke(root, &check, false);
    assert_eq!(fs::read_to_string(&out).unwrap(), "stale");
    invoke(root, &build, true);
    invoke(root, &check, true);
    assert_eq!(fs::read_to_string(src).unwrap(), SOURCE);
}

#[test]
fn module_tree_and_ambiguous_modules() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("src/child")).unwrap();
    let modules = [
        (
            "lib.rs",
            "lib.rt",
            "//@ #![dialect(Rust)]\npub mod child;\n",
        ),
        (
            "child/mod.rs",
            "child.rt",
            "//@ #![dialect(Rust)]\npub mod nested;\n",
        ),
        ("child/nested.rs", "child/nested.rt", SOURCE),
    ];
    for (file, _, text) in modules {
        fs::write(root.join("src").join(file), text).unwrap();
    }
    fs::write(root.join("src/notes.txt"), "do not copy").unwrap();
    let build = ["--out-dir", "out", "src"];
    invoke(root, &build, true);
    for (_, file, text) in modules {
        assert_eq!(
            fs::read_to_string(root.join("out").join(file)).unwrap(),
            text.replacen("//@", "   ", 1)
        );
    }
    assert!(!root.join("out/child/mod.rt").exists());
    assert!(!root.join("out/notes.txt").exists());
    invoke(root, &["src", "--check", "--out-dir", "out"], true);

    fs::write(root.join("src/child.rs"), SOURCE).unwrap();
    let err = invoke(root, &build, false);
    assert!(String::from_utf8_lossy(&err.stderr).contains("child.rt"));
}

#[test]
fn failed_conversion_leaves_existing_outputs_untouched() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::create_dir(root.join("out")).unwrap();
    fs::write(root.join("src/a.rs"), SOURCE).unwrap();
    fs::write(
        root.join("src/b.rs"),
        "//@ #![dialect(Rust)]\n//@ let x = 1;\n",
    )
    .unwrap();
    fs::write(root.join("out/a.rt"), "original").unwrap();
    let err = invoke(root, &["src", "--out-dir", "out"], false);
    assert!(String::from_utf8_lossy(&err.stderr).contains("b.rs:2:"));
    assert_eq!(
        fs::read_to_string(root.join("out/a.rt")).unwrap(),
        "original"
    );
    assert!(!root.join("out/b.rt").exists());
}

#[test]
fn reject_mixed_or_overlapping_trees() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let build = ["src", "--out-dir", "out"];
    fs::create_dir(root.join("src")).unwrap();
    invoke(root, &build, false);
    fs::write(root.join("src/lib.rs"), SOURCE).unwrap();
    for dst in ["src", "src/out", ".", "missing/../src/out"] {
        invoke(root, &["src", "--out-dir", dst], false);
    }
    assert!(!root.join("src/out").exists());
    fs::write(root.join("src/other.rt"), "unrelated").unwrap();
    invoke(root, &build, false);
    assert!(!root.join("out").exists());
    fs::remove_file(root.join("src/other.rt")).unwrap();
    invoke(root, &build, true);
    for extra in ["other.rt", "lib.rs", "notes.txt"] {
        let path = root.join("out").join(extra);
        fs::write(&path, "unrelated").unwrap();
        invoke(root, &["src", "--out-dir", "out", "--check"], false);
        invoke(root, &build, false);
        assert_eq!(fs::read_to_string(&path).unwrap(), "unrelated");
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn reject_symlinks_and_never_truncate_a_linked_source() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let build = ["src", "--out-dir", "out"];
    fs::create_dir(root.join("src")).unwrap();
    fs::create_dir(root.join("out")).unwrap();
    let input = root.join("src/lib.rs");
    let destination = root.join("out/lib.rt");
    fs::write(&input, SOURCE).unwrap();

    symlink("src", root.join("alias")).unwrap();
    invoke(root, &["alias", "--out-dir", "out"], false);
    invoke(root, &["src", "--out-dir", "alias/out"], false);
    symlink(&input, root.join("src/linked.rs")).unwrap();
    invoke(root, &build, false);
    fs::remove_file(root.join("src/linked.rs")).unwrap();
    symlink(&input, &destination).unwrap();
    invoke(root, &build, false);
    fs::remove_file(&destination).unwrap();

    fs::hard_link(&input, &destination).unwrap();
    invoke(root, &build, true);
    assert_eq!(fs::read_to_string(input).unwrap(), SOURCE);
    assert_eq!(fs::read_to_string(destination).unwrap(), EXPECTED);
}
