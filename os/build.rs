//! Link the user binaries in name order, preceded by the batch loader's table.

use std::fs::{read_dir, File};
use std::io::{Result, Write};

const TARGET_PATH: &str = "../user/build/bin/";
const MAX_APP_NUM: usize = 16;
const APP_SIZE_LIMIT: u64 = 0x20000;

fn main() -> Result<()> {
    println!("cargo:rerun-if-changed=../user/src/");
    println!("cargo:rerun-if-changed={TARGET_PATH}");

    let mut apps = Vec::new();
    for entry in read_dir(TARGET_PATH)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "bin") {
            let size = entry.metadata()?.len();
            assert!(
                (1..=APP_SIZE_LIMIT).contains(&size),
                "{} has invalid size {size}",
                path.display()
            );
            apps.push(path);
        }
    }
    assert!(apps.len() <= MAX_APP_NUM, "too many applications");
    apps.sort_by(|a, b| a.file_stem().cmp(&b.file_stem()));

    let mut f = File::create("src/link_app.S")?;
    writeln!(
        f,
        r#"    .section .data
    .align 3
    .global _num_app
_num_app:
    .quad {}"#,
        apps.len()
    )?;

    // Always emit n+1 boundaries, including a sentinel for an empty batch.
    for i in 0..apps.len() {
        writeln!(f, "    .quad app_{i}_start")?;
    }
    match apps.len().checked_sub(1) {
        Some(last) => writeln!(f, "    .quad app_{last}_end")?,
        None => writeln!(f, "    .quad 0")?,
    }

    // Give the linker table the exact extent of the Rust extern static.
    if apps.len() < MAX_APP_NUM {
        writeln!(f, "    .zero {}", (MAX_APP_NUM - apps.len()) * 8)?;
    }

    for (index, app) in apps.iter().enumerate() {
        writeln!(
            f,
            r#"
    .global app_{index}_start
    .global app_{index}_end
app_{index}_start:
    .incbin "{}"
app_{index}_end:"#,
            app.display()
        )?;
    }
    Ok(())
}
