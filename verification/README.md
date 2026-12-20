# 第一章的内核与平台验证

两条构建路径都编译 [kernel](../os/src/kernel/mod.rs) 和 [hal](../os/src/hal/mod.rs)。启动顺序直接写在 [boot::run](../os/src/kernel/boot.rs) 中，两个入口调用同一个泛型函数。

| 构建 | 入口 | 平台实现 | 输出 |
| --- | --- | --- | --- |
| 部署 | [rust_main](../os/src/main.rs) | [Rv64](../os/src/platform/mod.rs) | Cargo 编译的 RV64 内核，由 RustSBI 和 QEMU 运行 |
| 验证 | [main.rt](main.rt) | [Model](platform.rt) | Rattle 在 x86-64 Linux 目标模型下检查的程序 MIR |

两个入口各启动一次。RV64 从链接符号和编译时 `LOG` 取得参数，设备未停机时进入 `wfi` 等待。验证入口从 [Model::at_boot](platform.rt) 取得平台和参数，调用同一个 `kernel::boot::run`，证明已提交 `0x5555` 后结束。模型只描述请求，不模拟设备停机或等待循环。

## 在 os 目录运行

```sh
make run
make run LOG=TRACE
make mir
make verify
make dual
make check
make check-bss
```

- `make run` 使用 [内核依赖](../README.md)，加载 `target/riscv64gc-unknown-none-elf/release/os.bin` 到 `0x80200000`。
- `make mir` 只执行转换和前端 `rattle mir`，快速检查模块和代码。输出在 `target/verification/preview/`。
- `make verify` 重新提取源码，依次运行 `contracts → theorem → typing → verdict --mir`。检查结果和 `ch1.mir` 保存在 `target/verification/verified/`。每次执行都会先移除对应模式下的旧产物。
- `make dual` 执行 `build` 和 `verify`。`make check` 增加反例、宿主测试和 QEMU 回归。`make check-bss` 单独使用 GDB 观察清零过程。

[run.py](run.py) 从本地 `main:tools/rs2rt` 提取并编译宿主工具，无需切换分支。`RS2RT` 可指定已有工具，`RATTLE` 默认取 PATH 中的 `rattle`，`RATTLE_ROOT` 默认指向工作区内的 `rattle/rattle`。逻辑库沿用上游 Linux 的构建清单，缺少预构建逻辑时调用 `bazel build //bazel:checked_linux_logic`。

## 提取哪些源码

每种模式下的 `src/` 都包含以下文件。请在源文件中编辑，生成目录会被重建。

| 输入 | 验证目录下的路径 | 内容 |
| --- | --- | --- |
| `os/src/hal/mod.rs` | `src/hal.rt` | 平台接口、Ghost 观察量和调用契约 |
| `os/src/kernel/mod.rs` | `src/kernel.rt` | 内核模块声明 |
| `os/src/kernel/{boot,bss,exit,logging,panic}.rs` | `src/kernel/*.rt` | 实际控制流、清零循环、编码、日志筛选和失败处理 |
| `verification/{main,platform}.rt` | `src/{main,platform}.rt` | 手写的验证入口和平台模块入口 |
| `verification/{lang_items,properties}.rt` | `src/{lang_items,properties}.rt` | Rattle 语言项和性质模块入口 |
| `verification/platform/*.rt` | `src/platform/*.rt` | 内存、控制台和退出设备模型，保留子模块层级 |
| `verification/properties/*.rt` | `src/properties/*.rt` | 按主题组织的组合性质与系统级性质 |

`rs2rt` 将独立行 `//@` 替换为等宽空白，检查标注位置及擦除后的 Rust 语法。脚本再次使用 `--check` 核对生成树。RV64 专有的入口汇编、链接符号、MMIO、SBI、格式化及等待循环保留在部署路径。

## 平台模型

[platform.rt](platform.rt) 组装 `Model`，将各子模块的状态映射到 HAL 的 Ghost 成员，并把平台调用转发给对应模型。[验证入口](main.rt) 通过 `Model::at_boot` 获得一组初态。模型实例用相对地址 `[0, 4096)` 表示一页 BSS，默认关闭日志。入口证明只依赖 `at_boot` 契约给出的有序端点、合法阈值和初始状态。[boot::run](../os/src/kernel/boot.rs) 的证明覆盖所有满足契约的参数，包括空区间和 0 到 5 的全部日志阈值。

| 子模块 | 状态和操作 |
| --- | --- |
| [memory.rt](platform/memory.rt) | `Memory` 维护清零游标、终点和一个任意地址的字节值。每次写入推进游标，仅在地址匹配时改变观察值。 |
| [console.rt](platform/console.rt) | `Console` 维护初始化、问候、日志输出和 panic 报告阶段，检查下一个请求的日志级别。 |
| [device.rt](platform/device.rt) | `ExitDevice` 记录是否已提交退出请求及其命令字，只允许提交一次。 |

控制台的阶段始终早于 `specs.sent`。只有退出设备收到命令后，整体平台的 `phase` 才变为 `specs.sent`。

## 平台契约如何限制控制流

[Platform](../os/src/hal/mod.rs) 的 Ghost 成员只在证明中使用。每个调用者必须满足相应的前置条件。接口约束调用次序，[平台模型](platform.rt) 的每个方法还要证明自己的实现满足后置条件。共享函数对任何满足相应契约和终止条件的实现进行证明。

- **清零。** [bss::clear](../os/src/kernel/bss.rs) 接受有序的半开区间。每次写入必须位于当前游标、低于终点且值为零，调用后游标恰好前进一个字节。[循环不变式](proofs/Invariants.antt) 维护游标与偏移量的等式，并以剩余字节数证明终止。对任意给定的地址和旧字节，[cleared](specs/Lib.antt) 描述已经清零的前缀及其余位置的旧值。因此清零函数返回时，区间内为零，区间外不变。此性质限于模型中的清零操作，日志初始化随后可以修改全局变量。
- **初始化和输出。** 只有清零完成才能初始化日志，只有初始化后才能问候。问候之后，[logging::emit](../os/src/kernel/logging.rs) 按编译时选定的阈值筛选段信息。每个输出请求必须匹配 [独立定义的段级别](specs/Lib.antt)，从阈值逐级递减到零。阈值为零时仍然问候。
- **正常退出。** 只有完成规定的输出才能请求 `0x5555`。[exit_word](../os/src/kernel/exit.rs) 保留三个特殊命令，其余输入的低 16 位移到高半字，低半字为 `0x3333`。发送后进入终态，不能再提交第二条命令。
- **Panic。** [平台 panic handler](../os/src/platform/lang_items.rs) 使用独立的诊断上下文，调用 [panic::fail](../os/src/kernel/panic.rs)。该路径必须先请求报告错误，再提交 `0x13333`。这项证明从进入失败处理函数开始，不推断异常一定能转入该处理函数。

## 组合性质与系统级性质

[properties.rt](properties.rt) 只声明子模块。`theorem` 会检查各模块中的证明函数，正常启动无需调用它们。新增性质时，在 `properties/` 下编写相应的 `.rt` 文件并在模块入口声明，构建脚本会保留目录层级。

| 子模块 | 第一章检查的性质 |
| --- | --- |
| [memory.rt](properties/memory.rt) | 清零后区间内的任意字节为零，区间外的字节保持原值，包括地址恰好等于 `end` 的情况。 |
| [panic.rt](properties/panic.rt) | 调用内核的 panic 处理流程后，退出设备收到失败命令 `0x13333`。 |
| [exit.rt](properties/exit.rt) | 重置命令原样通过，普通状态 `0x10001` 编码为 `0x13333`。 |

[语言项](lang_items.rt) 提供验证所需的最小运行支持。[Lib.antt](proofs/Lib.antt) 提供自动证明规则及检查算术失败时的 `failed_operator` 证明，后者改编自 Rattle 的 `library/core/proofs/Process.antt`，见 [Apache 2.0 许可证](proofs/LICENSE)。

## MIR 与外部代码

`rattle verdict --mir` 在程序级检查后输出已验证的 MIR。正式路径未使用 `--only`、`--sliced`、`--unproved` 或附加公理。`--image FILE` 是外部代码链接时提供给 Rattle 的宿主映像输入，与 `--mir` 互斥。此路径对外部函数的契约需要显式假设，不能用来验证 RV64 镜像。两条构建路径之间不传递 MIR。

## 回归与证明边界

- [反例检查](run.py) 在临时副本中改变实现，保留契约和证明。15 项改动涵盖编码、长度、漏写、写错值、重复或越界写入、跳过或推迟清零、跳过问候、日志段错误、提前或重复退出、遗漏退出和 panic 处理错误。每个反例都要求 `contracts` 成功，随后 `theorem` 在指定目标给出反例。
- [宿主测试](tests.rs) 记录逐字节操作及所有平台请求，检查空区间、极值、日志序列和退出状态。[QEMU 测试](qemu.py) 从当次 ELF 读取符号，检查五种日志级别、未知值和关闭日志。正常路径只向 `0x100000` 发出一次 32 位 `0x5555` 写入。临时副本在问候处触发真实 panic，预期输出位置和消息，写入 `0x13333`，进程退出码为 1。
- [GDB 检查](bss_gdb.py) 在进入 `rust_main` 时检查栈顶并预填非零 BSS，在首个写入后记录下界前的 64 字节，在 `log::set_logger` 入口确认整个区间清零且两侧哨兵未变。所用 GDB 须支持 Python，默认命令为 `gdb-multiarch`，可用 `GDB` 覆盖。

形式化结论依赖平台接口。真实运行还依赖单核独占、链接布局、栈与 BSS 分离、可写权限、日志配置映射、SBI 和设备行为。证明只覆盖发出的请求及模型中的状态变化。设备可能直接停机，若返回则由平台执行 `wfi`。没有对真实硬件调用给出终止性保证，也没有证明 Rust 2021 与 Rattle 方言完全等价或 RV64 机器码正确。
