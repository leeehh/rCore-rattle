# rCore 与 Rattle

本项目用同一份 Rust 源码构建 RV64 内核和 Rattle 验证程序。部署侧用 QEMU 运行内核，验证侧用 AnTT 检查共享代码的契约和系统性质。

## 双编译验证框架

### 两条构建路径

`os/src/kernel/` 实现内核逻辑，`os/src/hal/` 定义硬件抽象层（HAL）的接口和契约。两条路径共享这两个目录，分别提供入口和平台实现。

```mermaid
flowchart TD
    source["共享 Rust 源码<br/>os/src/kernel/ · os/src/hal/"]
    source -->|部署| rust["Cargo + rustc"]
    board["os/src/main.rs<br/>os/src/platform/"] --> rust
    rust --> image["RV64 ELF · os.bin"]
    image --> run["RustSBI + QEMU"]

    source -->|验证| convert["rs2rt 提取带契约的 .rt"]
    convert --> rattle["Rattle 生成证明义务"]
    model["验证入口、平台模型与组合性质<br/>verification/"] --> rattle
    spec["AnTT 规格<br/>verification/specs/"] --> rattle
    rattle --> check["AnTT 检查证明"]
    proof["手写证明<br/>verification/proofs/"] --> check
    check --> verdict["verdict --mir"]
    verdict --> mir["经过验证的 MIR"]
```

`rustc` 将 `//@` 标注视为注释。[rs2rt](tools/rs2rt/README.md) 将这些标注还原为 Rattle 契约和证明语句，保留源码行号。修改共享逻辑时编辑原始 `.rs`，生成的 `.rt` 可在 `os/target/verification/verified/src/` 查看。两条路径独立生成产物，验证所得的 MIR 不参与 RV64 编译或链接。

### 从函数契约到系统性质

```mermaid
flowchart BT
    logic["AnTT 依赖类型理论<br/>命题、归纳类型、证明项"]
    sep["分离逻辑<br/>所有权、借用、资源分离"]
    contract["Hoare 风格函数契约<br/>requires、ensures、循环不变量"]
    semantics["操作语义与精化证明<br/>具体状态、抽象状态、迁移关系"]
    system["系统级性质<br/>跨模块组合、有限执行中的不变量"]
    logic --> sep --> contract --> semantics --> system
```

- **局部推理**　Rattle 用分离逻辑处理所有权和借用。函数只需描述自己使用的资源，调用方可保留其他独立资源的不变量。
- **函数契约**　调用方证明前置条件 `requires` 成立，函数实现保证正常返回时满足后置条件 `ensures`。`#[total]` 还要求函数在模型的执行假设下终止且不发生 panic。Rattle 按函数生成证明义务，验证入口无需枚举全部执行路径。
- **平台模型**　HAL 用 `ghost` 描述仅在证明中观察的状态。验证模型实现同一组接口，记录内存变化和设备请求。真实平台负责执行相应的硬件操作。
- **系统性质**　在 AnTT 中定义状态及其迁移关系，用函数后置条件约束具体迁移，通过精化证明把具体行为映射到抽象语义，再对有限迁移序列归纳。`verification/properties/` 用于组合多个函数的契约，检查跨模块性质。

### 验证范围

正式验证在 x86-64 Linux 模型下进行，结论以函数前提和 HAL 契约成立为条件。入口汇编、链接布局、寄存器、SBI 和 MMIO 等平台操作由 QEMU 回归和 GDB 现场检查补充验证。两种编译器的语义等价性及 RV64 机器码正确性仍在形式化证明范围之外。

## 分支与使用方式

| 分支 | 职责 |
| --- | --- |
| `main` | 公用框架、标注转换器、项目说明和可直接运行的基础内核 |
| `chN` | 各章参考内核，用于对照运行行为 |
| `chN-rattle` | 在对应参考内核上独立开发，维护共享代码、平台模型、规格和证明 |

目前第 1、2 章已接入双编译框架。将 `N` 设为章节号，在仓库根目录执行以下命令。需要[外部用户程序](#外部用户程序)的章节请先在对应分支准备好 `user/`。

```bash
N=1
git switch "ch${N}-rattle"
cd os
make run
make verify
```

| 在 `os/` 下执行 | 用途 |
| --- | --- |
| `make build` | 编译 RV64 内核 |
| `make run` | 构建并通过 QEMU 启动内核 |
| `make run LOG=TRACE` | 启用 TRACE 日志 |
| `make mir` | 转换后调用前端 `rattle mir`，输出到 `target/verification/preview/`，跳过证明 |
| `make verify` | 执行 `contracts → theorem → typing → verdict --mir`，输出到 `target/verification/verified/` |
| `make dual` | 完成部署构建和正式验证 |
| `make check` | 运行正式验证、反例检查、宿主 Rust 测试和 QEMU 回归 |

前三条命令也可在 `main` 使用。各章的具体契约、证明边界和 GDB 检查命令见对应分支的 `verification/README.md`。

## 公用工具与章节接入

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
4. 参照已接入章节的 `verification/run.py` 设置章节名、提取目录和反例，在 `os/Makefile` 接入验证命令。框架只在生成目录将 `name/mod.rt` 映射到 `name.rt`。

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
| 运行现场观察 | 启用 Python 支持的 `gdb-multiarch`，可用 `GDB` 指定命令 |

验证默认从 `PATH` 调用 `rattle`，从仓库根目录的 `../rattle/rattle` 加载逻辑库。缺少预构建逻辑库时，框架会执行 `bazel build //bazel:checked_linux_logic`。可用 `RATTLE`、`RATTLE_ROOT` 和 `RS2RT` 分别指定编译器、Rattle 源码目录和已构建的转换器。

### 构建和测试转换器

在 `main` 分支的仓库根目录执行。完整测试需要 `rattle` 在 `PATH` 中。

```bash
cargo build --release --manifest-path tools/rs2rt/Cargo.toml
cargo test --manifest-path tools/rs2rt/Cargo.toml --all-targets -- --include-ignored
```

### 外部用户程序

第 2 至 8 章共用 `user/`。首次安装时，切换到对应章节分支后，在仓库根目录执行以下命令。

```bash
git clone https://github.com/LearningOS/rCore-Tutorial-Test.git user
git -C user apply ../scripts/user-nightly.patch
```

`ch9` 使用仓内的 `user-ch9/`。QEMU 需支持 VirtIO 和用户模式网络，宿主机需留出 UDP 6200 和 TCP 6201 端口。在 `os/` 下使用 `make run TEST=1` 运行用户测试，使用 `make run GUI=on` 启动图形界面。
