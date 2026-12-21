//! Link the user binaries in name order, preceded by the resident loader's table.

use std::fs::{read_dir, File};
use std::io::{Result, Write};
use std::path::Path;

const TARGET_PATH: &str = "../user/build/bin/";
const MAX_APP_NUM: usize = 16;
const APP_SIZE_LIMIT: u64 = 0x20000;

/// The flat image alone omits BSS. Check the linked user ELF too so that
/// the user entry's own zeroing cannot silently overlap the next slot.
fn check_elf(index: usize, bin: &Path) -> Result<()> {
    let path = Path::new("../user/build/elf")
        .join(bin.file_stem().unwrap())
        .with_extension("elf");
    let elf = std::fs::read(&path)?;
    let image = std::fs::read(bin)?;
    let word = |i: usize| u64::from_le_bytes(elf[i..i + 8].try_into().unwrap());
    let half = |i: usize| u16::from_le_bytes(elf[i..i + 2].try_into().unwrap());
    let base = 0x8040_0000 + index as u64 * APP_SIZE_LIMIT;
    assert!(
        elf.starts_with(b"\x7fELF\x02\x01") && half(18) == 243,
        "expected a RV64 ELF"
    );
    assert_eq!(
        word(24),
        base,
        "{} linked to wrong task slot",
        path.display()
    );
    assert_eq!(half(54), 56, "unexpected program header size");
    let mut entry = false;
    for j in 0..half(56) {
        let off = word(32).checked_add(56 * u64::from(j)).unwrap() as usize;
        let header = elf
            .get(off..)
            .and_then(|data| data.get(..56))
            .expect("bad ELF segment header");
        if u32::from_le_bytes(header[..4].try_into().unwrap()) != 1 {
            continue;
        }
        let start = word(off + 16);
        let size = word(off + 32);
        let memory = word(off + 40);
        assert!(
            word(off + 24) == start
                && base <= start
                && size <= memory
                && start
                    .checked_add(memory)
                    .is_some_and(|end| end <= base + APP_SIZE_LIMIT),
            "{} would overrun its slot",
            path.display()
        );
        if size > 0 {
            let from = word(off + 8) as usize;
            let to = (start - base) as usize;
            let data = elf
                .get(from..)
                .and_then(|data| data.get(..size as usize))
                .expect("bad ELF file extent");
            assert!(
                image.get(to..to + size as usize) == Some(data),
                "ELF and binary differ"
            );
            entry |= start == base && header[4] & 1 != 0;
        }
    }
    assert!(entry, "entry must be file-backed and executable");
    Ok(())
}

fn main() -> Result<()> {
    println!("cargo:rerun-if-changed=../user/src/");
    println!("cargo:rerun-if-changed={TARGET_PATH}");

    println!("cargo:rerun-if-changed=../user/build/elf/");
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
    assert!(!apps.is_empty(), "empty application set");
    assert!(apps.len() <= MAX_APP_NUM, "too many applications");
    apps.sort_by(|a, b| a.file_stem().cmp(&b.file_stem()));

    for (i, path) in apps.iter().enumerate() {
        check_elf(i, path)?;
    }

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

    // Emit n+1 boundaries and pad the complete table to 18 words.
    for i in 0..apps.len() {
        writeln!(f, "    .quad app_{i}_start")?;
    }
    writeln!(f, "    .quad app_{}_end", apps.len() - 1)?;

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
