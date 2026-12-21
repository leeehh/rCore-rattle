# rCore 与 Rattle

本项目逐章实现和验证 rCore。双编译使用同一份 Rust 内核逻辑，分别生成可在 QEMU 中运行的 RV64 内核和经过 Rattle、AnTT 验证的中间表示（MIR）。已有开发环境时，可直接查看[运行与验证前两章](#运行与验证前两章)。

## 分支与进度

| 分支 | 内容 |
| --- | --- |
| `main` | 公用双编译框架、标注转换器和项目说明。`os/` 保留可直接运行的基础内核。 |
| `ch1` 至 `ch9` | 各章参考实现，用于对照运行行为。 |
| `ch1-rattle` | 已接入双编译，覆盖 BSS 清零、启动顺序、问候与日志、正常退出和 panic 处理。 |
| `ch2-rattle` | 已接入双编译，覆盖批次调度、装载窗口、初始现场、Trap 与 write、exit。AnTT 定义应用状态和迁移，证明有限执行中每个应用至多启动一次。 |
| `ch3-rattle` 至 `ch9-rattle` | 各章独立开发分支，目前与对应参考分支一致。 |

## 双编译验证方案

### 一份内核，两条构建路径

在已接入验证的章节分支中，`os/src/kernel/` 保存内核实际执行的算法，`os/src/hal/` 定义硬件抽象层（HAL）的 trait 和契约。两条路径共享这两个目录，各自提供入口和平台实现。以装载应用为例，清零、复制和请求指令同步的顺序都写在共享的 `kernel::loader::load` 中。

| 环节 | 部署构建 | 验证构建 |
| --- | --- | --- |
| 入口 | `os/src/main.rs` 的 `rust_main` | `verification/main.rt` 的 `main` |
| 共享源码 | Cargo 和 rustc 直接编译 `.rs`，将 `//@` 行视作注释 | [rs2rt](tools/rs2rt/README.md) 递归提取 `kernel/`、`hal/`，将 `//@` 标注还原为 `.rt` 中的契约和证明语句 |
| 平台实现 | `os/src/platform/` 操作实际地址、寄存器和设备 | `verification/platform/` 实现同一组 HAL 接口，记录可观察的状态变化和请求 |
| 产物 | RV64 ELF 和 `os.bin`，由 RustSBI 在 QEMU 上启动 | x86-64 Linux 模型下通过检查的 Rattle MIR |

在章节的 `os/` 下运行 `make dual` 可一次完成 `make build` 和 `make verify`。两条路径独立生成产物，Rattle 输出的 MIR 不参与 RV64 内核的编译或链接。

转换器保留源码行号，并在擦除证明标注后对照原始 Rust 检查语法树和词法单元。驱动再用 `rs2rt --check` 核对生成文件。正式验证的 `.rt` 可在 `os/target/verification/verified/src/` 中查看，修改共享逻辑时编辑原始 `.rs`。

### 函数契约和分离逻辑

共享函数使用 Hoare 风格的契约。验证调用方时，Rattle 要求证明被调用函数的 `requires`，并允许调用方在函数返回后使用其 `ensures`。验证函数实现时，Rattle 检查它对任意满足前置条件的输入能否在返回时保证后置条件。`#[total]` 还要求函数在模型的执行假设下终止且不发生 panic。

Rattle 的底层分离逻辑处理所有权、借用和资源分离。例如第二章的 `Batch::on_trap` 先将系统调用端口和寄存器现场借给 `trap::handle`，再由 `self.resolve` 更新批次。由于 `trap::handle` 没有借用批次本身，调用结束后，`resolve` 仍可使用原有的批次不变量。契约中的 `×` 表示普通逻辑合取。

HAL 契约通过 `ghost` 声明只在证明中使用的观察量。例如装载窗口的 `watch` 和 `byte` 表示任意观察地址及其字节值。平台模型给出这些观察量的定义，共享装载循环据此证明镜像前缀正确、窗口尾部清零、窗口外的字节保持不变。RV64 内核无需维护这份观察记录。

### 第二章如何验证 Trap

`ch2-rattle` 的验证入口沿 `boot::run → batch::start → Batch::dispatch` 检查首次应用交接。真实内核随后执行 `sret`，用户程序触发 Trap 时，汇编保存现场，`trap_handler` 读取 `scause` 并调用共享的 `Batch::on_trap`。

**Rattle 按函数契约生成证明义务。** 即使验证入口没有调用 `on_trap`，该函数仍需对所有满足前置条件的输入履行契约。以下节选自 `os/src/kernel/batch.rs`，其中 `self.old` 和 `self.new` 分别表示可变借用开始和结束时的批次状态。

```rust
//@ requires valid { specs.Valid self.old }
//@ requires running { self.old.phase ≡ specs.running }
//@ ensures choice { result ≡ specs.trap_action cause cx.old.a7 cx.old.a0 }
//@ ensures step { specs.Step self.old result self.new }
```

验证时把保存的寄存器和 Trap 原因作为环境输入。完整契约还要求本次调用的观察记录初始为空，且 ECALL 的 PC 加 4 不溢出。后置条件同时约束寄存器现场和输出请求。

| 层次 | 第二章的检查内容 |
| --- | --- |
| 单步契约 | `Batch::dispatch` 和 `Batch::on_trap` 分别证明调度和 Trap 处理满足具体状态迁移关系 `Step`。 |
| 抽象语义 | `verification/specs/Lib.antt` 中的 `view` 将 Rust 的 `Batch` 映射到 `AppState`。`dispatch_refines` 和 `trap_refines` 证明具体的单步迁移符合抽象关系 `AppStep`。例如 `write` 返回后继续执行原应用，`exit` 后等待选择下一项。 |
| 有限执行 | `verification/proofs/Lib.antt` 对零步或多步关系 `Steps` 做归纳，证明合法迁移保持批次大小、游标不倒退，任意两次成功启动的应用编号严格递增。 |
| 跨函数组合 | `verification/properties/batch.rt` 的 `two_apps` 显式给出 Trap 输入，串联首个应用发生异常、第二个应用写入并退出、最后请求关机的过程。 |

### 证明边界与运行对照

`make mir` 调用前端 `rattle mir`，仅用于快速检查转换和编译。`make verify` 依次执行 `contracts → theorem → typing → verdict --mir`，由 AnTT 检查生成的证明和手写证明。[验证驱动](tools/verification/driver.py) 要求最终 MIR 非空，并拒绝带额外公理的结果。

证明覆盖满足 HAL 契约和输入前提的共享代码。例如第二章假设用户写缓冲区可读且内容为合法 UTF-8。有限步归纳只约束合法迁移序列，用户程序是否最终退出、真实硬件的完整执行轨迹以及两种编译器的语义等价性仍在证明范围之外。

`make check` 在临时副本中对共享代码做变异测试。例如，第二章将 `self.next += 1` 改为 `self.next += 2` 后，验证必须在指定的 `Step` 后置条件上失败。宿主 Rust 测试和 QEMU 回归随后检查运行行为。

部署侧用 GDB 观察实际内存和寄存器。第二章的 `make check-trap` 在 `trap_handler` 和 `__restore` 处读取保存帧，检查装载窗口、初始 PC 和 SP，并在 `write` 返回时核对 `sepc` 加 4、`a0` 等于写入长度、其余寄存器槽保持不变。汇编、链接布局、SBI、MMIO 和 RV64 机器码仍属于需要信任的部署环境。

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
| `make mir` | 快速编译，生成 `target/verification/preview/ch2.mir`，跳过证明 |
| `make verify` | 完成正式证明，生成 `target/verification/verified/ch2.mir` |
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
