# 第三章的多任务、时钟和现场切换

从 [rust_main](../os/src/main.rs) 和 [main.rt](main.rt) 读起。部署路径使用真实的 RV64 平台，验证路径使用 [Model](platform/mod.rt)。两个入口调用同一份 [boot::run 与 boot::start](../os/src/kernel/boot.rs)。验证入口以 10 个应用为例执行到任务 0 首次进入 U 态。后续事件由[组合性质](properties/system.rt)从任意满足前提的状态开始检查。

## 从启动到运行

1. [入口汇编](../os/src/entry.asm) 屏蔽 S 态中断并设置启动栈。[链接脚本](../os/src/linker.ld) 为它保留 64 KiB，放在清零区之前。共享代码按顺序清 BSS、初始化日志、打印问候与可见的段信息、初始化堆、安装 Direct 模式的 Trap 向量、读取镜像数量。
2. [构建脚本](../os/build.rs) 接受 1 到 16 个按名称排序的应用。它核对镜像与 ELF 的载入段、入口和含 BSS 的内存范围。[loader](../os/src/kernel/loader.rs) 为任务 `i` 清零从 `0x80400000 + i × 0x20000` 开始的 128 KiB，复制有效镜像。全部装载后统一请求一次 `fence.i`。[resident](properties/loader.rt) 用任意任务、偏移、源字节和原字节证明前缀复制与尾部补零。
3. 开启 STIE，向 SBI 请求第一次定时中断，创建 `Scheduler { total, current: 0, retired: 0 }`。此时 S 态全局中断仍被屏蔽。
4. [task::start](../os/src/platform/task.rs) 调用共享的 [context::initial](../os/src/kernel/context.rs) 初始化 16 个槽。每个任务有独立的 4 KiB 用户栈和 8 KiB 内核栈。首次切换把启动现场存入临时变量，从槽 0 恢复，以 `__restore` 为返回地址。用户帧中的 SPP 为 0，`sret` 后进入该应用的入口。
5. [populate](properties/scheduler.rt) 逐槽证明内核栈归属，建立 `BankOk` 和首次调度的 `Stable`。[switch::start](platform/switch.rt) 对任意合法槽号及布局证明首启的 PC、用户栈、状态字和 `sscratch`。

## 一次 Trap

[trap.S](../os/src/platform/trap/trap.S) 交换 `sp` 与 `sscratch`，保存 **34 个字的用户帧**。x0 与 x4 的槽保持原值，应用不能依赖任务私有的 `tp`。[trap_handler](../os/src/platform/trap/mod.rs) 读取完整的 `scause`、`stval`。共享的 [dispatch::on_trap](../os/src/kernel/dispatch.rs) 通过 [trap::handle](../os/src/kernel/trap/mod.rs) 更新用户帧，提交调度决定。

| 原因 | 帧和系统调用的效果 | 调度 |
| --- | --- | --- |
| `write(64)`、`get_time(169)`、`trace(410)` | `sepc += 4`，在 `a0` 写回结果 | 直接返回当前用户态 |
| `yield(124)` | `sepc += 4`，保留旧 `a0`，本任务恢复时才写 0 | 保留资格并轮转 |
| S 态时钟中断 `2^63 + 5` | 保留用户 PC 和全部用户寄存器，重新设定时钟 | 保留资格并轮转 |
| `exit(93)` | `sepc += 4`，报告有符号低 32 位退出码 | 标记退出并轮转 |
| StoreFault、StorePageFault、IllegalInstruction | 保留故障 PC，报告错误 | 终止当前任务并轮转 |
| 其他 Trap、未知调用、错误写入描述符 | 返回致命错误动作 | 平台 panic |

需要切换时，平台先结束对调度器和计数表的动态借用。[switch.S](../os/src/platform/switch.S) 将 **14 个字的内核现场**（`ra`、`sp`、`s0…s11`）写回旧槽，再从新槽读取。首次启动和恢复旧任务使用不同的返回地址。若只剩当前任务，先写后读使同槽切换也能恢复刚刚保存的值。若已无可运行者，平台保留完成 panic，经 SBI SRST 请求关机。

## 模型和定理

| 文件 | 关键性质 |
| --- | --- |
| [specs/Scheduler.antt](specs/Scheduler.antt) 和 [proofs/Scheduler.antt](proofs/Scheduler.antt) | 有效编号内，`current` 是唯一运行者，其余未退出者就绪。`SchedStep` 按从 1 到 `total` 的环形距离选择首个未退出者。`DONE = 16` 表示已全部退出，`KEEP = 17` 表示无需切换。 |
| [specs/Machine.antt](specs/Machine.antt) 和 [proofs/Machine.antt](proofs/Machine.antt) | `Saved` 和 `Restored` 描述用户帧，`Live`、`Handoff` 和 `Resumed` 描述内核现场。`Parked` 约束挂起槽未被覆盖，`resume_after` 证明再次选中时精确取回保存的 14 个字。 |
| [properties/system.rt](properties/system.rt) | `timer_switch` 和 `suspend_or_retire` 将 Trap 入口、共享调度和切换接成 `HandoffStep`。`syscall_return` 检查直接返回时的用户 PC、栈、计数和内存效果。`resume` 检查任务恢复后的帧和返回值。 |
| [specs/Syscall.antt](specs/Syscall.antt) 和 [properties/trap.rt](properties/trap.rt) | 每个任务独占一行 411 个计数器，有效编号先计数再分发。`trace(2, 410, 0)` 包含本次调用。验证读回写入字节、无效请求、时间结构的小端写入及区间外保持。 |
| [proofs/Invariants.antt](proofs/Invariants.antt) 和 [proofs/Lib.antt](proofs/Lib.antt) | 给出装载、扫描和初始现场表循环的不变式及终止度量，接入位移范围、逐槽初始化和首次栈归属证明。 |

`SchedSteps` 表示任意有限次调度。`Switches` 还记录现场表及活动现场变化。每次调用 `__switch` 时，编译器生成的栈帧和寄存器值可变，`SameStack` 要求内核仍在同一个任务的栈上执行。`stable_prefix`、`unique_execution` 和 `exited_is_not_restored` 证明有限路径上的唯一栈归属和退出不可恢复。`cpu_execution` 将归属联系到 CPU 的 `sp`。若内核栈向上展开不足 8 KiB，抵达某个合法的栈顶用户帧，`user_execution` 进一步证明返回 U 态后 `sscratch` 指向当前任务的内核栈顶。

## 时钟的抽象范围

[调度器](../os/src/kernel/task.rs) 只接收是否退出的决策。[时钟模型](platform/timer.rt) 允许任意正周期，区分时间推进、请求挂起和允许投递。[deferred](properties/timer.rt) 验证 SIE 屏蔽期间的到期请求可以等到 U 态再投递。重新设定的期限从新采样值计算，超过 64 位范围时饱和到最大值。

[板级换算](../os/src/hal/timer.rs) 使用 QEMU `virt` 设备树中 `/cpus/timebase-frequency` 的 10 MHz。这里的频率是时间计数器的时基。参考分支按 12.5 MHz 换算，在这台机器上会少报 20% 的经过时间。本分支以 10 tick 换算 1 微秒，100 Hz 的调度周期对应 100,000 tick。证明没有假定每次中断都能准时到达。

## 核验和信任边界

在 `os/` 运行 `make verify`，正式流程依次执行 `contracts`、`theorem`、`typing` 和 `verdict --mir`。共享 Rust 源码来自 `os/src/kernel/` 和 `os/src/hal/`，验证侧的 `.rt` 平台代码与组合性质也参与证明。前端 `make mir` 仅用于转换和快速检查。

- `make check` 会改动临时副本中的共享 Rust 和平台模型，要求指定证明目标失败。宿主测试枚举 1,966,082 种调度输入，并检查装载、启动、计数与 Trap。QEMU 使用相同的应用镜像对照参考分支，允许跨任务交错和时间采样不同。两个无 `yield` 的任务相互等待标志，只有发生抢占才能完成。
- `make check-bss` 用非零字节预填 BSS 并检查相邻保护区。`make check-trap` 在真实汇编边界检查寄存器、帧和 SBI 参数，给 `yield` 注入非零 `a0`，观察写回时机。
- 部署侧的汇编、链接布局、实际 CSR 与 SBI 行为、原始指针及栈展开依赖平台。第三章尚无页表隔离。用户访问须有效且不破坏内核、其他任务或挂起现场。证明限于单 hart、无嵌套干扰的模型，不覆盖任意用户程序的终止性、调度公平性和 RV64 机器码到模型的完整精化。
