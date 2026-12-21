# rCore · ch2-rattle

本分支实现第二章的批处理和 Trap。项目说明及公用双编译框架见本地 `main` 分支，状态迁移、契约和验证范围见[第二章验证说明](verification/README.md)。

## 依赖环境与工具版本

| 依赖 | 环境或版本 |
| --- | --- |
| 宿主环境 | Linux x86_64、Git、GNU Make、C 编译器、rustup、Python 3 |
| Rust 工具链 | `nightly-2026-08-15`（rustc 和 Cargo 均为 `1.99.0-nightly`） |
| 编译目标 | `riscv64gc-unknown-none-elf` |
| Rust 组件 | `rust-src`、`llvm-tools-preview`、`rustfmt`、`clippy` |
| cargo-binutils | `0.4.0`（`rust-objcopy`、`rust-objdump`） |
| QEMU | `11.0.2`（`qemu-system-riscv64`，`virt` 机型） |
| RustSBI | `0.4.1` Prototyper Jump，仓内已包含 `bootloader/rustsbi-qemu.bin` |
| 验证宿主 | x86_64 Linux、AVX2、tar、Bazelisk、Rattle 和 AnTT 逻辑库 |
| 验证框架 | 从本地 `main:tools` 读取，QEMU 差分测试使用本地 `ch2` 分支 |
| 可选现场观察 | 支持 Python 的 `gdb-multiarch`，可以用 `GDB` 指定命令 |

### 外部用户程序

第 2 至 8 章共用 `user/`。首次构建前，在 rCore 仓库根目录运行[准备脚本](scripts/setup-user.sh)。

```bash
./scripts/setup-user.sh
```

脚本在缺少 `user/` 时克隆 [rCore-Tutorial-Test](https://github.com/LearningOS/rCore-Tutorial-Test)，已有仓库则复用本地源码。它按需应用 `scripts/user-nightly.patch`，已打补丁时自动跳过。切换章节后可以重复执行。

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
| `make mir` | 快速转换并生成前端 MIR，跳过证明 |
| `make verify` | 运行正式证明，生成 `target/verification/verified/ch2.mir` |
| `make dual` | 构建 RV64 内核并运行正式验证 |
| `make check` | 正式验证、37 个反例、宿主 Rust 测试与 QEMU 对照 |
| `make check-bss` | 用 GDB 检查启动栈、BSS 清零和相邻字节 |
| `make check-trap` | 用 GDB 检查装载窗口、Trap 和实际恢复现场 |

默认使用 `CHAPTER=2 TEST=2 BASE=1`。验证命令从 `PATH` 调用 `rattle`，默认逻辑库位置为仓库旁的 `../rattle/rattle`。可通过 `RATTLE`、`RATTLE_ROOT`、`RS2RT`、`RCORE_TOOLS` 分别指定编译器、Rattle 源码、转换器和公用工具目录。
