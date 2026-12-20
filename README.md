# rCore 与 Rattle

本项目逐章实现和验证 rCore。部署时，Rust 编译器将内核编译为 RV64 程序，由 RustSBI 和 QEMU 启动。验证时，`rs2rt` 从同一份 Rust 源码提取带契约的模块，Rattle 和 AnTT 在平台模型上检查这些模块，输出经过验证的 MIR。

## 分支与进度

| 分支 | 内容 |
| --- | --- |
| `main` | 公用双编译框架、标注转换器和项目说明。`os/` 保留可直接运行的基础内核。 |
| `ch1` 至 `ch9` | 各章参考实现，用于对照运行行为。 |
| `ch1-rattle` | 已接入双编译，覆盖 BSS 清零、启动顺序、问候与日志、正常退出和 panic 处理。 |
| `ch2-rattle` | 已接入双编译，覆盖批次调度、装载窗口、初始现场、Trap 与 write、exit。AnTT 定义应用状态和迁移，证明有限执行中每个应用至多启动一次。 |
| `ch3-rattle` 至 `ch9-rattle` | 各章独立开发分支，目前与对应参考分支一致。 |

## 运行与验证前两章

以下以第二章为例，从仓库根目录执行。首次使用第二章需要先准备下方的[外部用户程序](#外部用户程序)。第一章将分支名改为 `ch1-rattle` 即可。只运行内核时执行到 `make run`，验证命令使用本地 `main` 分支中的工具。

```bash
git switch ch2-rattle
cd os
make run
make verify
```

| 在 `os/` 下执行 | 用途 |
| --- | --- |
| `make build` | 编译 RV64 内核 |
| `make run` | 构建并通过 QEMU 启动内核 |
| `make run LOG=TRACE` | 启动并输出五个级别的日志 |
| `make mir` | 运行前端 `rattle mir`，生成 `target/verification/preview/ch2.mir`，跳过证明 |
| `make verify` | 依次运行 `contracts → theorem → typing → verdict --mir`，生成 `target/verification/verified/ch2.mir` |
| `make dual` | 构建 RV64 内核并完成正式验证 |
| `make check` | 正式验证、反例（第一章 19 个，第二章 37 个）、宿主 Rust 测试和 QEMU 回归 |
| `make check-bss` | 用 GDB 预填 BSS，观察实际清零范围和边界 |
| `make check-trap` | 第二章专用，用 GDB 检查实际装载窗口、保存现场和返回寄存器 |

前三条命令也可在 `main` 使用。第一章的 MIR 文件名为 `ch1.mir`。第二章的 `make check` 使用本地 `ch2` 作为参考，在临时目录用同一批用户程序对照两个内核。可用下列命令查看两章的契约、模型和证明边界。

```bash
git show ch1-rattle:verification/README.md
git show ch2-rattle:verification/README.md
```

## 公用框架

| `main` 中的路径 | 职责 |
| --- | --- |
| [tools/rs2rt](tools/rs2rt/README.md) | 检查独立行 `//@` 标注，递归生成 Rattle 的 `.rt` 源码，核对生成结果 |
| [tools/verification/driver.py](tools/verification/driver.py) | 组装共享源码和章节模型，加载 AnTT 逻辑库，驱动 MIR 导出、正式证明与反例检查 |
| [tools/verification/lang_items.rt](tools/verification/lang_items.rt) | 提供共用语言项、字符串和算术失败处理 |
| [tools/verification/proofs/Lib.antt](tools/verification/proofs/Lib.antt) | 提供默认证明规则和 `failed_operator` 证明，附 [Apache 2.0 许可证](tools/verification/proofs/LICENSE) |

章节的 `verification/run.py` 通过 `git archive main:tools` 一次提取本地已提交的框架和转换器。构建期间保持当前分支不变。修改公用工具后，可用 `RCORE_TOOLS` 指定包含 `rs2rt/` 和 `verification/` 的本地工具目录进行联调。

### 章节如何接入

1. 在 `os/src/kernel/` 中实现内核逻辑，在 `os/src/hal/` 声明平台接口与契约。真实硬件操作放在 `os/src/platform/`。
2. 在 `verification/main.rt` 中声明 `lang_items` 和共享模块，使用 `verification/platform/mod.rt` 提供的模型调用共享内核。组合性质放入 `verification/properties/`。
3. 在 `verification/specs/` 编写章节规格，在 `verification/proofs/` 补充循环不变式等证明。各章共用 `Rattle.rcore` 命名空间。验证优先读取当前章节的 `verification/proofs/Lib.antt`，缺少时使用框架的默认版本。
4. 参照 `ch1-rattle` 的 `verification/run.py` 设置章节名、提取目录和反例，在 `os/Makefile` 接入验证命令。框架只在生成目录将 `name/mod.rt` 映射到 `name.rt`。

验证目标为 x86-64 Linux 模型。证明覆盖共享代码在平台契约下的行为，包括它向平台提交的请求。入口汇编、链接布局、SBI、MMIO、实际设备行为和 RV64 机器码仍依赖部署环境，用 QEMU 和 GDB 做运行检查。

## 依赖环境与工具版本

| 依赖 | 环境或版本 |
| --- | --- |
| 宿主环境 | Linux x86_64、Git、GNU Make、C 编译器、rustup |
| Rust 工具链 | `nightly-2026-08-15`，rustc 和 Cargo 均为 `1.99.0-nightly` |
| 编译目标 | `riscv64gc-unknown-none-elf` |
| Rust 组件 | `rust-src`、`llvm-tools-preview`、`rustfmt`、`clippy` |
| cargo-binutils | `0.4.0`，提供 `rust-objcopy` 和 `rust-objdump` |
| QEMU | `11.0.2`，使用 `qemu-system-riscv64` 和 `virt` 机型 |
| RustSBI | `0.4.1` Prototyper Jump，仓内已包含 `bootloader/rustsbi-qemu.bin` |
| 验证环境 | AVX2、Python 3、tar、Bazelisk 1.31.0（命令名 `bazel`）、Bazel 9.3.1、Rattle 和 AnTT 逻辑库 |
| 启动与 Trap 观察 | 启用 Python 支持的 `gdb-multiarch`，可用 `GDB` 指定命令 |

验证默认从 `PATH` 调用 `rattle`，从仓库根目录的 `../rattle/rattle` 加载逻辑库。缺少预构建逻辑库时，框架会执行 `bazel build //bazel:checked_linux_logic`。可用 `RATTLE`、`RATTLE_ROOT` 和 `RS2RT` 分别指定编译器、Rattle 源码目录和已构建的转换器。

### 构建和测试转换器

在 `main` 分支的仓库根目录执行。完整测试需要 `rattle` 在 `PATH` 中。

```bash
cargo build --release --manifest-path tools/rs2rt/Cargo.toml
cargo test --manifest-path tools/rs2rt/Cargo.toml --all-targets -- --include-ignored
```

### 外部用户程序

`ch2` 和 `ch3` 还需要 Python 3。`ch2` 至 `ch8` 共用 `user/`。首次安装时从仓库根目录执行以下命令。

```bash
git switch ch2-rattle
git clone https://github.com/LearningOS/rCore-Tutorial-Test.git user
git -C user apply ../scripts/user-nightly.patch
```

`ch9` 使用仓内的 `user-ch9/`。QEMU 需支持 VirtIO 和用户模式网络，宿主机需留出 UDP 6200 和 TCP 6201 端口。在 `os/` 下使用 `make run TEST=1` 运行用户测试，使用 `make run GUI=on` 启动图形界面。
