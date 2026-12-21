# rCore · ch6-rattle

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

### 外部用户程序

第 2 至 8 章共用 `user/`。首次构建前，在 rCore 仓库根目录运行[准备脚本](scripts/setup-user.sh)。

```bash
./scripts/setup-user.sh
```

脚本在缺少 `user/` 时克隆 [rCore-Tutorial-Test](https://github.com/LearningOS/rCore-Tutorial-Test)，已有仓库则复用本地源码。它按需应用 `scripts/user-nightly.patch`，已打补丁时自动跳过。切换章节后可以重复执行。

## 构建与运行

在仓库根目录执行以下命令。当前 Makefile 从分支名提取的章节号会带上 `-rattle` 后缀，构建用户程序时需显式指定 `CHAPTER=6`。

```bash
cd os
make run CHAPTER=6
```

| 在 `os/` 下执行 | 用途 |
| --- | --- |
| `make build CHAPTER=6` | 仅构建 |
| `make run CHAPTER=6 LOG=TRACE` | 启动并输出 TRACE 日志 |

进入用户终端后，输入 `ch6b_usertest` 运行本章基础测试。
