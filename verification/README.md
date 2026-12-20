# 第一章的内核与平台验证

两条构建路径都编译 [kernel](../os/src/kernel/mod.rs) 和 [hal](../os/src/hal/mod.rs)。启动顺序直接写在 [boot::run](../os/src/kernel/boot.rs) 中，两个入口调用同一个泛型函数。

| 构建 | 入口 | 平台实现 | 输出 |
| --- | --- | --- | --- |
| 部署 | [rust_main](../os/src/main.rs) | [Rv64](../os/src/platform/mod.rs) | Cargo 编译的 RV64 内核，由 RustSBI 和 QEMU 运行 |
| 验证 | [main.rt](main.rt) | [Model](platform/mod.rt) | Rattle 在 x86-64 Linux 目标模型下检查的程序 MIR |

两个入口各启动一次。RV64 从链接符号和编译时 `LOG` 取得参数，直接以 `kernel::boot::run` 结束。`boot::run` 和 `panic::fail` 的最后一步都是 `port.request_exit(...)`，返回类型 `crate::Exit` 由入口定义。

- RV64 使用 `type Exit = !`。[qemu::exit](../os/src/platform/qemu.rs) 向 `0x100000` 写入一次退出命令，设备若未停机就循环执行 `wfi`。正常退出与 panic 共用这条路径。
- 验证和宿主测试使用 `type Exit = ()`，记录命令后返回。验证入口从 [Model::at_boot](platform/mod.rt) 取得参数，调用同一个 `kernel::boot::run`，证明已提交 `0x5555`。模型不模拟设备停机或等待循环。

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

[run.py](run.py) 从本地 `main:tools` 一次提取 `rs2rt/` 和 `verification/`，将第一章的模块列表和反例交给公用驱动。可用 `git show main:tools/verification/driver.py` 阅读驱动。只运行 RV64 内核时，无需加载这些工具。

`RCORE_TOOLS` 可指向同时包含 `rs2rt/` 和 `verification/` 的本地工具目录。`RS2RT` 可单独指定已有的转换器。`RATTLE` 默认取 PATH 中的 `rattle`，`RATTLE_ROOT` 默认指向工作区内的 `rattle/rattle`。逻辑库沿用上游 Linux 的构建清单，缺少预构建逻辑时调用 `bazel build //bazel:checked_linux_logic`。

## 提取哪些源码

源码中的目录模块使用 `mod.rs` 或 `mod.rt` 作为入口。Rattle 解析 `mod name;` 时读取 `name.rt`，因此构建脚本只在生成目录中将 `name/mod.rt` 映射为 `name.rt`。请直接编辑源码，生成目录会被重建。

| 输入 | 验证目录下的路径 | 内容 |
| --- | --- | --- |
| `os/src/hal/mod.rs` | `src/hal.rt` | 平台接口、Ghost 观察量和调用契约 |
| `os/src/kernel/mod.rs` | `src/kernel.rt` | 内核模块声明 |
| `os/src/kernel/boot.rs` | `src/kernel/boot.rt` | 启动顺序、问候、五段日志和退出请求 |
| `os/src/kernel/console.rs` | `src/kernel/console.rt` | 公用打印宏和当前控制台的绑定 |
| `os/src/kernel/{bss,exit,logging,panic}.rs` | `src/kernel/*.rt` | 清零循环、编码、日志筛选和失败处理 |
| `verification/main.rt` | `src/main.rt` | 本章验证入口 |
| `main:tools/verification/lang_items.rt` | `src/lang_items.rt` | 公用 Rattle 语言项 |
| `verification/platform/mod.rt` | `src/platform.rt` | 平台模型入口 |
| `verification/platform/{memory,console,device}.rt` | `src/platform/*.rt` | 内存、控制台和退出设备模型 |
| `verification/properties/mod.rt` | `src/properties.rt` | 组合性质与系统级性质的模块入口 |
| `verification/properties/{memory,panic,exit}.rt` | `src/properties/*.rt` | 按主题组织的证明函数 |

`rs2rt` 将独立行 `//@` 替换为等宽空白，检查标注位置及擦除后的 Rust 语法。脚本再次使用 `--check` 核对生成树。RV64 专有的入口汇编、实际链接符号、MMIO、SBI、`core::fmt` 渲染及等待循环保留在部署路径。

## 公用打印宏

[kernel/console.rs](../os/src/kernel/console.rs) 定义 `print!` 和 `println!`。`rs2rt` 随整个 `kernel/` 将它转换为 `kernel/console.rt`，Rust 和 Rattle 分别展开宏。验证构建只从 `os/src/` 读取 `kernel/` 和 `hal/`。平台模型由 `verification/platform/` 独立提供。

[boot::run](../os/src/kernel/boot.rs) 在 `with_console!(port, { ... })` 中直接调用 `println!("[kernel] Hello, world!")` 和五条带地址的 `println!`。这个作用域把输出交给当前的 `port.print`，让验证模型能检查调用顺序。RV64 的 panic 路径可以直接使用全局输出，不依赖日志初始化。

部署时，Rust 的 `format_args!` 产生 `core::fmt::Arguments`，[SBI 控制台](../os/src/platform/sbi.rs) 格式化后逐字符输出。验证时，[console.rt](platform/console.rt) 将 `format_args!` 建模为格式串和实参，支持本章使用的无参数和两个 `u64` 参数两种形式。Rattle 检查格式串的字节、参数个数和地址顺序。实际十六进制渲染和设备输出由宿主测试及 QEMU 回归检查。

## 平台模型

[platform/mod.rt](platform/mod.rt) 组装 `Model`，将各子模块的状态映射到 HAL 的 Ghost 成员，并把平台调用转发给对应模型。[验证入口](main.rt) 通过 `Model::at_boot` 获得一组初态。模型实例用相对地址 `[0x14000, 0x15000)` 表示一页 BSS，默认关闭日志。入口证明只依赖 `at_boot` 契约给出的有序端点、合法阈值和初始状态。[boot::run](../os/src/kernel/boot.rs) 的证明覆盖所有满足契约的参数，包括空区间和 0 到 5 的全部日志阈值。

| 子模块 | 状态和操作 |
| --- | --- |
| [memory.rt](platform/memory.rt) | `Memory` 维护清零游标、终点和一个任意地址的字节值。每次写入推进游标，仅在地址匹配时改变观察值。 |
| [console.rt](platform/console.rt) | `Console` 维护初始化、问候、日志输出和 panic 报告阶段，检查格式串、实参和下一个应输出的日志级别。 |
| [device.rt](platform/device.rt) | `ExitDevice` 记录是否已提交退出请求及其命令字，只允许提交一次。 |

控制台的阶段始终早于 `specs.sent`。只有退出设备收到命令后，整体平台的 `phase` 才变为 `specs.sent`。

## 平台契约如何限制控制流

[Platform](../os/src/hal/mod.rs) 的 Ghost 成员只在证明中使用。每个调用者必须满足相应的前置条件。接口约束调用次序，[平台模型](platform/mod.rt) 的每个方法还要证明自己的实现满足后置条件。共享函数对任何满足相应契约和终止条件的实现进行证明。

- **清零。** [bss::clear](../os/src/kernel/bss.rs) 接受有序的半开区间。每次写入必须位于当前游标、低于终点且值为零，调用后游标恰好前进一个字节。[循环不变式](proofs/Invariants.antt) 维护游标与偏移量的等式，并以剩余字节数证明终止。对任意给定的地址和旧字节，[cleared](specs/Lib.antt) 描述已经清零的前缀及其余位置的旧值。因此清零函数返回时，区间内为零，区间外不变。此性质限于模型中的清零操作，日志初始化随后可以修改全局变量。
- **初始化和输出。** 只有清零完成才能初始化日志，只有初始化后才能问候。问候之后，内核通过 [logging::enabled](../os/src/kernel/logging.rs) 按阈值筛选各段。每个输出请求必须符合 [AnTT 规格](specs/Lib.antt)，包括级别、颜色、空格、换行和端点。普通段先打印下界，启动栈先打印栈顶。剩余级别从阈值逐级递减到零。阈值为零时只打印问候。
- **正常退出。** 只有完成规定的输出才能请求 `0x5555`。[exit_word](../os/src/kernel/exit.rs) 保留三个特殊命令，其余输入的低 16 位移到高半字，低半字为 `0x3333`。发送后进入终态，不能再提交第二条命令。
- **Panic。** [平台 panic handler](../os/src/platform/lang_items.rs) 使用独立的诊断上下文，调用 [panic::fail](../os/src/kernel/panic.rs)。该路径必须先请求报告错误，再提交 `0x13333`。这项证明从进入失败处理函数开始，不推断异常一定能转入该处理函数。

## 组合性质与系统级性质

[properties/mod.rt](properties/mod.rt) 只声明子模块。`theorem` 会检查各模块中的证明函数，正常启动无需调用它们。新增性质时，在 `properties/` 下编写相应的 `.rt` 文件并在模块入口声明，构建脚本会保留目录层级。

| 子模块 | 第一章检查的性质 |
| --- | --- |
| [memory.rt](properties/memory.rt) | 清零后区间内的任意字节为零，区间外的字节保持原值，包括地址恰好等于 `end` 的情况。 |
| [panic.rt](properties/panic.rt) | 调用内核的 panic 处理流程后，退出设备收到失败命令 `0x13333`。 |
| [exit.rt](properties/exit.rt) | 重置命令原样通过，普通状态 `0x10001` 编码为 `0x13333`。 |

各章使用 `Rattle.rcore` 命名空间。`make verify` 将本目录下的两份证明文件交给 `rattle theorem`。

- [proofs/Lib.antt](proofs/Lib.antt) 定义默认自动证明规则，并手写算术失败处理函数 `failed_operator` 的证明。该证明改编自 Rattle 的 `library/core/proofs/Process.antt`，附 [Apache 2.0 许可证](proofs/LICENSE)。
- [proofs/Invariants.antt](proofs/Invariants.antt) 定义 BSS 清零循环的不变式和终止度量。

本章的 `proofs/Lib.antt` 从 `main:tools/verification/proofs/Lib.antt` 引入，后续可直接在本章查看和修改。驱动仅在本章缺少该文件时使用框架的默认版本。

## MIR 与外部代码

`rattle verdict --mir` 在程序级检查后输出已验证的 MIR。正式路径未使用 `--only`、`--sliced`、`--unproved` 或附加公理。`--image FILE` 是外部代码链接时提供给 Rattle 的宿主映像输入，与 `--mir` 互斥。此路径对外部函数的契约需要显式假设，不能用来验证 RV64 镜像。两条构建路径之间不传递 MIR。

## 回归与证明边界

- [反例检查](run.py) 在临时副本中改变实现，保留契约和证明。19 项改动覆盖退出编码、内存写入、初始化次序、问候、日志格式、地址选择、阈值和 panic。每项都要求 `contracts` 成功且 `theorem` 在指定目标失败。11 项 `boot::run` 改动还要在同一份修改过的源码上运行宿主 `normal_boot` 测试，重现 BSS 未清零或启动事件序列不匹配。其余 8 项要求证明器给出具体反例。
- [宿主测试](tests.rs) 记录逐字节操作及所有平台请求，检查初始化前的公用宏、空区间、极值、完整输出和退出状态。[QEMU 测试](qemu.py) 从当次 ELF 读取符号，检查五种日志级别、未知值和关闭日志。正常路径只向 `0x100000` 发出一次 32 位 `0x5555` 写入。临时副本在问候处触发真实 panic，预期输出位置和消息，写入 `0x13333`，进程退出码为 1。
- [GDB 检查](bss_gdb.py) 在 `rust_main` 的首条指令前检查初始栈顶。仅在这次测试中，GDB 将栈指针下移 64 字节，避免启动栈占用下界哨兵。随后预填非零 BSS 和两侧各 64 字节的哨兵，观察首字节清零，在 `log::set_logger` 入口确认整个区间清零且两侧哨兵未变。所用 GDB 须支持 Python，默认命令为 `gdb-multiarch`，可用 `GDB` 覆盖。

形式化结论依赖平台接口。真实运行还依赖单核独占、链接布局、栈与 BSS 分离、可写权限、日志配置映射、SBI 和设备行为。证明只覆盖发出的请求及模型中的状态变化。设备可能直接停机，若返回则由平台执行 `wfi`。没有对真实硬件调用给出终止性保证，也没有证明 Rust 2021 与 Rattle 方言完全等价或 RV64 机器码正确。
