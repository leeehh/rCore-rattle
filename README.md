# rCore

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

`ch2` 和 `ch3` 还需要 Python 3。

`ch9` 使用仓内的 `user-ch9/`。QEMU 需支持 VirtIO 和用户模式网络，宿主机需留出 UDP 6200 和 TCP 6201 端口。

### 外部用户程序

`ch2` 至 `ch8` 共用 `user/`。仅在首次安装时从仓库根目录执行以下命令。

```bash
git switch ch2  # 也可选择 ch3 至 ch8
git clone https://github.com/LearningOS/rCore-Tutorial-Test.git user
git -C user apply ../scripts/user-nightly.patch
```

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
| `make run TEST=1` | `ch9` 运行用户测试 |
| `make run GUI=on` | `ch9` 启动图形界面 |

### [标注转换工具 rs2rt](tools/rs2rt/README.md)

在 `main` 分支的仓库根目录执行。导出 MIR 需要 `rattle` 在 `PATH` 中。

```bash
cargo build --release --manifest-path tools/rs2rt/Cargo.toml
tools/rs2rt/target/release/rs2rt tools/rs2rt/fixtures/shared --out-dir target/rs2rt/src
rattle mir --crate-name shared --output target/rs2rt/shared.mir target/rs2rt/src/lib.rt
```
