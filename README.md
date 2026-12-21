# rCore · ch1-rattle

本分支实现第一章。项目说明和公用框架由 `main` 维护，可用 `git show main:README.md` 查看。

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
| 验证宿主 | x86_64 Linux、AVX2、Python 3、tar、Bazelisk、Rattle 及 AnTT 逻辑库 |
| 可选 BSS 观察 | 启用 Python 支持的 gdb-multiarch，可用 `GDB` 指定命令 |
| 验证框架 | 默认从本地 `main:tools` 读取驱动和转换器，也可用 `RCORE_TOOLS` 指定工具目录 |

## 构建与运行

第一章只启动内核，不加载用户程序，无需运行 [setup-user.sh](scripts/setup-user.sh)。

在仓库根目录执行以下命令。`make run` 会自动构建并启动 QEMU。

```bash
cd os
make run
```

| 在 `os/` 下执行 | 用途 |
| --- | --- |
| `make build` | 仅构建 |
| `make run LOG=TRACE` | 启动并输出 TRACE 日志 |
| `make mir` | 快速编译 kernel 和 HAL，生成 `target/verification/preview/ch1.mir` |
| `make verify` | 跑通证明和 `verdict --mir`，生成 `target/verification/verified/ch1.mir` |
| `make dual` | 构建 RV64 内核并运行正式验证 |
| `make check` | 正式验证、19 个反例、宿主 Rust 测试和 QEMU 测试 |
| `make check-bss` | 用 GDB 在 QEMU 中预填 BSS，检查清零和边界 |

验证命令默认使用 `PATH` 中的 `rattle` 和与本仓库并列的 `../rattle/rattle`。自定义路径和[验证范围](verification/README.md)见验证目录。

```bash
cd os
make dual RATTLE_ROOT=/path/to/rattle/rattle RATTLE=/path/to/rattle/binary
```
