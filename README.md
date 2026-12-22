# rCore · ch7-rattle

第七章在 easy-fs 和多进程内核上实现管道、文件描述符复制、重定向、带参数的 exec 和信号处理。RV64 部署与 Rattle 验证共用内核算法、HAL 契约和 easy-fs 逻辑。模型和证明范围见[第七章验证说明](verification/README.md)。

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
| QEMU 差分检查 | 本地 `ch7` 或 `origin/ch7` |
| GDB 现场检查 | 支持 Python 的 `gdb-multiarch`，可用 `GDB` 指定命令 |

## 构建与运行

首次构建时在 rCore 根目录执行以下命令。[准备脚本](scripts/setup-user.sh) 在缺少 `user/` 时克隆 [rCore-Tutorial-Test](https://github.com/LearningOS/rCore-Tutorial-Test)，已有仓库则复用，并按需应用 [nightly 补丁](scripts/user-nightly.patch)和[第七章测试修正](scripts/user-ch7.patch)。后者修正 `kill` 的 SIGSTOP 参数，并让跨进程测试在子进程装好处理函数后发送信号、确认收到后再退出。已有 `user/` 的工作区切到本章后也应执行一次脚本。

```bash
./scripts/setup-user.sh
cd os
make run
```

默认使用 `CHAPTER=7 TEST=7 BASE=1`。看到 `>> ` 后可逐条运行以下命令，按 `Ctrl+A` 再按 `x` 退出 QEMU。

```text
ch7b_pipetest
ch7b_pipe_large_test
ch2b_hello_world > audit7
ch7b_cat audit7
ch7b_sig_tests
ch7b_usertest
```

`ch7b_usertest` 运行 16 个子进程。扩展镜像中的 `ch7_usertest` 列表为空，扩展回归还需运行 `ch6_usertest`。shell 支持 `<` 和 `>` 重定向，管道由应用调用 `pipe` 创建。

| 在 `os/` 下执行 | 用途 |
| --- | --- |
| `make build` | 构建 RV64 内核，用 easy-fs-fuse 将用户 ELF 打包为 16 MiB 磁盘镜像 |
| `make run` | 构建并启动 QEMU，默认镜像含 35 个 ELF |
| `make run BASE=2` | 启动含 65 个 ELF 的扩展测试镜像 |
| `make run LOG=TRACE` | 输出启动段信息与系统调用日志 |
| `make mir` | 生成前端 MIR，跳过证明 |
| `make verify` | 验证共享代码与模型，生成 `target/verification/verified/ch7.mir` |
| `make dual` | 构建部署内核、磁盘镜像并执行正式验证 |
| `make check` | 正式验证、变异检查、宿主测试、QEMU 差分与边界测试 |
| `make check-bss` | 用 GDB 检查启动栈、BSS 清零与相邻字节 |
| `make check-trap` | 用 GDB 检查切换、跳板、Trap 现场与 exec 换根 |
| `make check-block` | 构建后用 GDB 检查 VirtIO 队列、DMA 映射和扇区读写 |
| `make check-pipe` | 用独立镜像运行 1000 轮管道测试，逐轮核对父子进程的字节和与完成标志 |
| `make check-signal` | 用独立镜像观察 SIGUSR1 投递、sigreturn 和恢复后的 37 个现场字 |

**每次执行 `make build` 都会重建 `user/target/riscv64gc-unknown-none-elf/release/fs.img`**，包括通过 `run`、`dual` 或 `check-block` 触发的构建。需要保留来宾写入的文件时，请先备份该镜像。

可通过 `RATTLE`、`RATTLE_ROOT`、`RS2RT`、`RCORE_TOOLS` 分别指定编译器、Rattle 源码、转换器和公用工具目录。变异检查默认串行，内存充足时可运行 `make check RCORE_CHECK_JOBS=8`。
