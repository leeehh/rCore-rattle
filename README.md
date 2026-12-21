# rCore · ch3-rattle

本分支实现第三章的多任务和时钟抢占。公用双编译框架位于本地 `main` 分支。契约、硬件模型和证明边界见[第三章验证说明](verification/README.md)。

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
| 验证框架 | 本地 `main:tools`，默认读取同级 `../rattle/rattle` 的逻辑库 |
| QEMU 差分检查 | 本地 `ch3` 或 `origin/ch3`，以及 `device-tree-compiler` 提供的 `fdtget` |
| GDB 现场检查 | 支持 Python 的 `gdb-multiarch`，可用 `GDB` 指定命令 |

### 外部用户程序

第 2 至 8 章共用 `user/`。首次构建前，在 rCore 仓库根目录运行[准备脚本](scripts/setup-user.sh)。

```bash
./scripts/setup-user.sh
```

脚本在缺少 `user/` 时克隆 [rCore-Tutorial-Test](https://github.com/LearningOS/rCore-Tutorial-Test)，已有仓库则复用本地源码。它按需应用 `scripts/user-nightly.patch`，已打补丁时自动跳过。切换章节后可以重复执行。

## 构建与运行

在仓库根目录执行以下命令。默认使用 `CHAPTER=3 TEST=3 BASE=1`。

```bash
cd os
make run
```

| 在 `os/` 下执行 | 用途 |
| --- | --- |
| `make build` | 构建 RV64 内核 |
| `make run` | 构建并运行 10 个基础应用 |
| `make run LOG=TRACE` | 输出启动段信息与系统调用日志 |
| `make run BASE=2` | 运行 13 个应用，包括 sleep、sleep1 和 trace |
| `make mir` | 生成前端 MIR，跳过证明 |
| `make verify` | 执行正式证明，生成 `target/verification/verified/ch3.mir` |
| `make dual` | 构建 RV64 内核并执行正式验证 |
| `make check` | 正式验证、变异检查、宿主 Rust 测试、QEMU 差分和边界检查 |
| `make check-bss` | 用 GDB 观察真实启动栈、BSS 清零和相邻字节 |
| `make check-trap` | 用 GDB 核对装载、Trap 帧、切换、定时器和关机请求 |

最后一个任务退出后保留原版 `All applications completed!` panic，随后由 RustSBI 关机。其他 panic 仍需排查。

验证可通过 `RATTLE`、`RATTLE_ROOT`、`RS2RT`、`RCORE_TOOLS` 指定编译器、Rattle 源码、转换器和公用工具目录。变异检查默认串行，内存充足时可运行 `make check RCORE_CHECK_JOBS=8`。
