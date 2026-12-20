//! Compile the same Rust modules for the host, with independent expectations.
#[path = "../os/src/shared/mod.rs"]
mod shared;

use shared::{boot, bss, exit};

#[test]
fn exit_codes() {
    for upper in [0u32, 1, 0xffff] {
        for lower in 0..=0xffff {
            let code = upper * 65536 + lower;
            let encoded = lower * 65536 + 0x3333;
            assert_eq!(exit::encode(code), encoded);
            let expected = match code {
                0x5555 | 0x13333 | 0x7777 => code,
                _ => encoded,
            };
            assert_eq!(exit::exit_word(code), expected);
        }
    }
}

#[test]
fn clear_every_byte_once() {
    for start in 0..=256 {
        for end in 0..=256 {
            let addresses = (0..bss::clear_len(start, end)).map(|i| bss::byte_at(start, end, i));
            assert!(addresses.eq(start..end));
        }
    }
}

#[test]
fn extreme_bounds() {
    let bounds = [0, 1, 0x8021_4000, 0x8021_5000, u64::MAX - 1, u64::MAX];
    for start in bounds {
        for end in bounds {
            let len = end.saturating_sub(start);
            assert_eq!(bss::clear_len(start, end), len);
            for i in [0, 1, len.saturating_sub(1), len, u64::MAX] {
                let address = start.checked_add(i).filter(|&a| a < end).unwrap_or(end);
                assert_eq!(bss::byte_at(start, end, i), address);
            }
        }
    }
}

#[test]
fn normal_boot() {
    use boot::Action::*;
    let (steps, code) = boot::plan();
    assert!(matches!(
        steps,
        [ClearBss, InitLog, Greet, Text, Rodata, Data, Stack, Bss]
    ));
    assert_eq!(exit::exit_word(code), 0x5555);
    for ceiling in 0..=5 {
        let visible = (1..=5).rev().filter(|&level| boot::enabled(level, ceiling));
        assert!(visible.eq((1..=ceiling).rev()));
    }
}
