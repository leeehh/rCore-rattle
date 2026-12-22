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
| 验证工具 | Python 3.10+、Rattle、AnTT 和本地 `main:tools`，将 `rattle` 放入 PATH |
| 可选调试工具 | `gdb-multiarch`、`tmux`、`device-tree-compiler` |

第九章使用仓内的 `user-ch9/`，无需运行 [setup-user.sh](scripts/setup-user.sh)。QEMU 需支持 VirtIO 块设备、GPU、键鼠和用户模式网络（SLIRP），宿主机需留出 UDP 6200 和 TCP 6201 端口。

`make run` 优先使用 `$HOME/.local/bin/qemu-system-riscv64`，该文件不存在时从 `PATH` 查找。可以用 `make run QEMU=/path/to/qemu-system-riscv64` 指定其他安装路径。

## 构建与运行

在仓库根目录执行以下命令。`make run` 会自动构建并启动 QEMU。

```bash
cd os
make run
```

| 在 `os/` 下执行 | 用途 |
| --- | --- |
| `make kernel` | 仅编译内核，追加 `MODE=debug` 可构建调试版 |
| `make build` | 构建内核、用户程序和文件系统镜像 |
| `make run OFFLINE=1` | 工具链已安装且依赖已缓存时离线构建并启动 |
| `make run LOG=TRACE` | 启动并输出 TRACE 日志 |
| `make run TEST=1` | 启动 `usertests`，成功时打印 `Usertests passed!` 并关机 |
| `make run GUI=on` | 启用图形界面，需要支持图形显示的 QEMU 和可用的桌面会话 |
| `make fdt` | 导出并打印 QEMU 设备树 `virt.out` |
| `make gdbserver`、`make gdbclient` | 分别在两个终端启动 QEMU 和调试器，可用 `GDB` 指定调试器 |

默认无窗口启动，出现 `>> ` 提示符后可输入 `hello_world`。每次运行都会重新打包磁盘镜像。


## 双编译与验证

在 `os/` 运行下列命令。部署和验证共用 `os/src/kernel/`、`os/src/hal/` 和 `easy-fs/src/verified/`。详见[验证入口与证明范围](verification/README.md)。

| 命令 | 用途 |
| --- | --- |
| `make mir` | 生成前端 MIR |
| `make verify` | 检查契约、AnTT 证明和类型，输出 `target/verification/verified/ch9.mir` |
| `make dual` | 构建 RV64 内核、应用镜像并完成正式验证 |
| `make check` | 运行 `check-host` 与 `check-qemu` |
| `make check-host` | 正式验证、变异测试、Rust 单元测试和文件系统测试 |
| `make check-qemu` | 在独立镜像上对照 `ch9` 和当前内核，需要宿主机 UDP 26099 空闲 |
| `make check-bss check-trap check-block` | 使用支持 Python 的 GDB 分别检查清零、Trap 现场和异步磁盘读写 |
