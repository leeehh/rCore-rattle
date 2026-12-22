# rCore · ch6-rattle

第六章通过 VirtIO 块设备挂载 easy-fs，从磁盘加载用户程序。部署内核和验证程序共用内核逻辑、HAL 契约与 easy-fs 算法。代码范围、硬件模型和证明边界见[第六章验证说明](verification/README.md)。

## 依赖环境与工具版本

| 依赖 | 环境或版本 |
| --- | --- |
| 宿主环境 | Linux x86_64、Git、GNU Make、C 编译器、rustup、Python 3 |
| Rust 工具链 | `nightly-2026-08-15`（rustc 和 Cargo 均为 `1.99.0-nightly`） |
| 编译目标 | `riscv64gc-unknown-none-elf` |
| Rust 组件 | `rust-src`、`llvm-tools-preview`、`rustfmt`、`clippy` |
| cargo-binutils | `0.4.0`（`rust-objcopy`、`rust-objdump`、`rust-nm`） |
| QEMU | `11.0.2`（`qemu-system-riscv64`，`virt` 机型） |
| RustSBI | `0.4.1` Prototyper Jump，仓内已包含 `bootloader/rustsbi-qemu.bin` |
| 验证环境 | AVX2、tar、Bazelisk、Rattle 和 AnTT 逻辑库 |
| 公用验证框架 | 本地 `main:tools`，默认从 `../rattle/rattle` 读取逻辑库 |
| QEMU 差分检查 | 本地 `ch6` 或 `origin/ch6` |
| GDB 现场检查 | 支持 Python 的 `gdb-multiarch`，可用 `GDB` 指定命令 |

## 构建与运行

首次构建时在 rCore 根目录执行以下命令。[准备脚本](scripts/setup-user.sh) 在缺少 `user/` 时克隆 [rCore-Tutorial-Test](https://github.com/LearningOS/rCore-Tutorial-Test)，已有仓库则复用，并按需应用 [nightly 补丁](scripts/user-nightly.patch)。

```bash
./scripts/setup-user.sh
cd os
make run
```

默认使用 `CHAPTER=6 TEST=6 BASE=1`。看到 `>> ` 后先运行 `ch6b_filetest_simple` 创建 `filea`，再运行 `ch6b_cat` 读取它。基础测试集使用 `ch6b_usertest`。使用 `BASE=2` 时还可运行 `ch6_file0` 至 `ch6_file3` 和 `ch6_usertest`。按 `Ctrl+A` 再按 `x` 退出 QEMU。

| 在 `os/` 下执行 | 用途 |
| --- | --- |
| `make build` | 构建 RV64 内核，用 easy-fs-fuse 将用户 ELF 打包为 16 MiB 磁盘镜像 |
| `make run` | 构建并启动 QEMU，默认镜像含 24 个 ELF |
| `make run BASE=2` | 启动含 53 个 ELF 的扩展测试镜像 |
| `make run LOG=TRACE` | 输出启动段信息与系统调用日志 |
| `make mir` | 生成前端 MIR，跳过证明 |
| `make verify` | 验证共享代码与模型，生成 `target/verification/verified/ch6.mir` |
| `make dual` | 构建部署内核、磁盘镜像并执行正式验证 |
| `make check` | 正式验证、变异检查、宿主测试、QEMU 差分与边界测试 |
| `make check-bss` | 用 GDB 检查启动栈、BSS 清零与相邻字节 |
| `make check-trap` | 用 GDB 检查切换、跳板、Trap 现场与 exec 换根 |
| `make check-block` | 构建后用 GDB 检查 VirtIO 队列、DMA 映射和扇区读写 |

**每次执行 `make build` 都会重建 `user/target/riscv64gc-unknown-none-elf/release/fs.img`**，包括通过 `run`、`dual` 或 `check-block` 触发的构建。需要保留来宾写入的文件时，请先备份该镜像。

可通过 `RATTLE`、`RATTLE_ROOT`、`RS2RT`、`RCORE_TOOLS` 分别指定编译器、Rattle 源码、转换器和公用工具目录。变异检查默认串行，内存充足时可运行 `make check RCORE_CHECK_JOBS=8`。
