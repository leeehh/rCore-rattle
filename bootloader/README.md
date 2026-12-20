# QEMU 上的 RustSBI

在 `os/` 目录运行 `make run` 即可使用仓内的 `rustsbi-qemu.bin`。它是从 [RustSBI v0.4.1](https://github.com/rustsbi/rustsbi/releases/tag/v0.4.1) 源码编译的 [Prototyper Jump 固件](https://github.com/rustsbi/rustsbi/tree/v0.4.1/prototyper#3-jump-firmware)，采用上游默认配置和 [MIT 许可](LICENSE-RustSBI-MIT)。QEMU 的 `virt` 机器提供设备树，固件从 `0x80000000` 启动，跳到 `0x80200000` 执行内核。

## 重新构建

从 rCore 仓库根目录执行以下命令。使用项目的 Rust 工具链、`rust-src`、`llvm-tools-preview`、`riscv64gc-unknown-none-elf` 和 `cargo-binutils 0.4.0`。上游没有随版本发布 Cargo.lock，[rustsbi.lock](rustsbi.lock) 保存了本次构建的依赖版本。路径裁剪用于去掉固件中本机的绝对路径。

```bash
(
    set -eu
    bootloader="$PWD/bootloader"
    src="$(mktemp -d)"
    git clone --branch v0.4.1 --depth 1 https://github.com/rustsbi/rustsbi.git "$src"
    cd "$src"
    cp "$bootloader/rustsbi.lock" Cargo.lock
    export RUSTUP_TOOLCHAIN=nightly-2026-08-15
    export CARGO_UNSTABLE_TRIM_PATHS=true CARGO_PROFILE_RELEASE_TRIM_PATHS=all
    cargo prototyper --jump
    cp target/riscv64gc-unknown-none-elf/release/rustsbi-prototyper-jump.bin \
        "$bootloader/rustsbi-qemu.bin"
)
```
