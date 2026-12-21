# rCore · ch9-rattle

## 依赖环境与工具版本

| 依赖 | 环境或版本 |
| --- | --- |
| 宿主环境 | Linux x86_64、Git、GNU Make、C 编译器、rustup |
| Rust 工具链 | `nightly-2026-08-15`（rustc 和 Cargo 均为 `1.99.0-nightly`） |
| 编译目标 | `riscv64gc-unknown-none-elf` |
| Rust 组件 | `rust-src`、`llvm-tools-preview`、`rustfmt`、`clippy` |
| cargo-binutils | `0.4.0`（`rust-objcopy`、`rust-objdump`） |
| QEMU | `11.0.2`（`qemu-system-riscv64`，`virt` 机型） |
| RustSBI | `0.4.1` Prototyper Jump，仓内已包含 `bootloader/rustsbi-qemu.bin` |

第九章使用仓内的 `user-ch9/`，无需运行 [setup-user.sh](scripts/setup-user.sh)。QEMU 需支持 VirtIO 和用户模式网络，宿主机需留出 UDP 6200 和 TCP 6201 端口。

## 构建与运行

在仓库根目录执行以下命令。`make run` 会自动构建并启动 QEMU。

```bash
cd os
make run
```

| 在 `os/` 下执行 | 用途 |
| --- | --- |
| `make build` | 仅构建 |
| `make run LOG=TRACE` | 启动并输出 TRACE 日志 |
| `make run TEST=1` | 运行用户测试 |
| `make run GUI=on` | 启动图形界面 |
