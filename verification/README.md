# 第二章的批处理、应用状态与 Trap

从 [rust_main](../os/src/main.rs) 和 [main.rt](main.rt) 看起。两个入口都调用 [boot::run](../os/src/kernel/boot.rs) 创建批次，再调用各自平台的 `batch::start`。验证中的 `main` 选取 7 个应用的示例，执行到首次交接。共享契约量化所有合法批次大小。后续用户执行可能产生的任意合法 Trap，由共享函数的契约和[组合性质](properties/batch.rt)分别检查。

## 从启动到下一次用户执行

1. [入口汇编](../os/src/entry.asm) 设置启动栈。共享内核清空 BSS，初始化日志，输出问候及可见的段信息，安装 Trap 向量，读取应用数量。HAL 要求日志全部交付后才能安装向量，安装后才能读取应用表。正常启动返回 `Batch::new(n)`。
2. [Batch::dispatch](../os/src/kernel/batch.rs) 只在待选状态调用。若 `next < total`，调用 `install(next)`，完成后将游标恰好加一。若已耗尽，直接请求 `0x5555`，不访问下一项。这也覆盖空批次。
3. [RV64 适配器](../os/src/platform/batch.rs) 从链接表取本次镜像范围。平台模型和真实适配器都调用共享的 `prepare`，后者调用 [loader::load](../os/src/kernel/loader.rs) 清窗、复制并同步指令，随后构造[初始现场](../os/src/kernel/trap/context.rs)。第一次启动把现场写入内核栈顶下方的 34 个字，交给 `__restore`。
4. [trap.S](../os/src/platform/trap/trap.S) 保存用户现场，进入 [trap_handler](../os/src/platform/trap/mod.rs)。平台读取 CSR，把原始 `scause` 与现场传给共享的 `Batch::on_trap`。它调用 [trap::handle](../os/src/kernel/trap/mod.rs) 和 [syscall](../os/src/kernel/syscall/mod.rs)，更新现场并提交一次批次迁移。
5. 写成功时，汇编恢复更新后的原现场。应用退出或被终止时，内核释放当前批次的借用，调度下一个应用，用新现场覆盖原槽位。致命错误走原有 panic 路径，[panic::fail](../os/src/kernel/panic.rs) 先报告再写 `0x13333`。

## 应用执行状态与迁移

[specs/Lib.antt](specs/Lib.antt) 中的 `State` 是 Rattle 从实际 Rust 结构 `Batch { total, next, phase }` 生成的类型。批次跨 Trap 保存在单核的 `CURRENT` 中。抽象函数 `view` 将该记录映射成 `AppState`。执行期间游标已经指向下一项，所以当前应用的编号为 `next - 1`。

| 交接前 | 条件与可观察事件 | 交接后 |
| --- | --- | --- |
| `selecting i` | `i < n`，装载并启动 `launch i` | `executing i` |
| `executing i` | ECALL 64，fd 为 1，`returned i address len` | `executing i` |
| `executing i` | ECALL 93，`exited i code` | `selecting (i + 1)` |
| `executing i` | StoreFault、StorePageFault、IllegalInstruction，`killed i cause` | `selecting (i + 1)` |
| `executing i` | 未知调用、错误 fd、其他 Trap，`fatal i` | `aborted i` |
| `selecting n` | `shutdown` | `finished` |

`Valid` 约束 `next ≤ total ≤ 16` 和各阶段的合法游标。`Initial` 要求从待选的编号 0 开始。`Step` 规定共享状态的一次迁移，其中 0 到 6 对应 Trap 动作，7 代表调度。`Steps` 由零步和首步接有限后缀两个构造子组成。`AppStep` 用上表的应用编号和事件描述行为，独立于 Rust 阶段编码。用户在两次内核入口之间的执行抽象为下一次保存的寄存器和 Trap 原因。

[proofs/Lib.antt](proofs/Lib.antt) 中的系统性质与共享函数直接相连。

- `dispatch_refines` 和 `trap_refines` 将 `dispatch` 和 `on_trap` 的 `Step` 后置条件投影到 `AppStep`。参数、退出码、现场及输出请求由 `on_trap` 其余后置条件约束。
- `batch_prefix` 对 `Steps` 归纳，证明任意有限执行前缀保持合法状态，批量大小固定，游标不会倒退。
- `no_replay` 允许两次成功装载之间存在任意有限段迁移，证明后一次应用编号严格更大。`terminal` 证明完成和失败状态没有后继。
- [properties/batch.rt](properties/batch.rt) 检查任意合法数量下的首次交接，组合运行“应用 0 触发 StoreFault、应用 1 写入并退出、关机”，并检查任意未知调用进入失败态。

## 分项证明

| 范围 | 共享程序保证 | 证明和模型 |
| --- | --- | --- |
| 第一章启动与 panic | BSS 每个字节清零且区间外不变，按级别提交问候和日志，panic 先报告再失败退出 | [启动契约](../os/src/hal/mod.rs)、[BSS 性质](properties/memory.rt)、[panic 性质](properties/panic.rt) |
| C2.1 批次游标 | 只选择当前编号，成功启动后恰好推进一次，耗尽时直接完成 | [Launcher](../os/src/hal/batch.rs)、[批次模型](platform/batch.rt)、`Steps` 归纳 |
| C2.2 装载和初始现场 | 任意观察地址在前缀中等于源字节，窗口尾部清零，窗口外不变。先清窗，再复制，再 `fence.i`。入口为 `0x80400000`，使用本次用户栈，清除 SPP，其他通用寄存器槽初始化为零 | [Window](../os/src/hal/loader.rs)、[循环不变式与下降量](proofs/Invariants.antt)、[长镜像换短镜像](properties/loader.rt) |
| C2.3 Trap | 从旧 a7、a0、a1、a2 取参。ECALL 先使 sepc 加 4，正常返回只改 sepc 和 a0。非 ECALL 保持保存帧，按完整 cause 区分异常与中断 | [Trap 契约](../os/src/kernel/trap/mod.rs)、[现场性质](properties/trap.rt) |
| C2.4 write 和 exit | 正常写向输出层提交旧 a1 开始的 a2 个字节并返回长度。exit 取低 32 位解释为有符号数。错误 fd 只产生 trace，未知调用不发出写请求 | [系统调用端口](../os/src/hal/syscall.rs)、[事件模型](platform/syscall.rt)、[请求性质](properties/trap.rt) |

## 在 os 目录复现

```bash
make run
make run LOG=TRACE
make mir
make dual
make check
make check-bss
make check-trap
```

- `make mir` 只生成前端 MIR。`make verify` 经 `contracts → theorem → typing → verdict --mir` 导出 `target/verification/verified/ch2.mir`，拒绝空文件或额外公理。`make dual` 同时完成部署构建与正式验证。
- [run.py](run.py) 从本地 `main:tools` 提取公用驱动，递归转换 `os/src/kernel/` 和 `os/src/hal/` 中的 Rust 文件。转换后的 `.rt` 与本目录手写的平台模型、性质和入口放在 `target/verification/verified/src/`。仅生成目录把 `name/mod.rt` 展平为 `name.rt`。
- `make check` 先做正式验证，再在临时目录逐项变异共享 Rust 代码。37 个反例必须在指定证明目标失败。数值反例或变异后的 Rust 运行结果提供见证。默认串行，有充足内存时可以用 `RCORE_CHECK_JOBS=4 make check`。随后运行 [11 个宿主测试](tests.rs)，其中包括 1,440 组 Trap 现场和所有 0 至 16 的批次大小。
- [QEMU 对照](qemu.py) 对参考 `ch2` 和当前分支使用同一组外部 `user/` 二进制。各自按 ELF 检查地址、装载表和嵌入字节，再对比默认和 TRACE 的应用输出、Trap 顺序与退出 MMIO。标准 7 个应用产生 1 次 StoreFault、2 次非法指令、61 次 write、4 次 exit。还检查其他日志级别、空批次、16 项、构建拒绝超限输入，以及未知系统调用 124 触发 panic。
- GDB 检查独立于 `make check`。`make check-bss` 观察启动清零和两侧保护区，`make check-trap` 观察实际装载窗口和恢复寄存器。默认使用 `gdb-multiarch`，可以通过 `GDB` 指定。

## 证明边界

Rattle 在 x86-64 Linux 模型上验证提取的共享代码和 HAL 请求。RV64 与验证构建共享 Rust 源文件，分别使用真实硬件适配器和模型。部署用 Rust 2021，提取用 Rattle 的 Rust 方言。共享层使用定宽整数、显式借用和数值运算，裸指针、CSR、汇编及外设写入留在平台层。两种编译器的等价性和 RV64 机器码由运行对照补充检查。

- 链接表必须有 `n + 1` 个有效边界。构建脚本限制数量和大小，链接器限制内核结尾，平台检查相邻区间。证明假设镜像可读，与独占的 `[0x80400000, 0x80420000)` 窗口分离，栈和入口有效。
- 假设单核、Trap 现场完整、ECALL 的 PC 加 4 可表示，平台兑现指令同步、堆栈切换、寄存器恢复和退出命令。启动输出契约覆盖格式串与参数，设备端实际字节输出由运行测试检查。
- write 假设用户范围可读、长度有效、内容是合法 UTF-8。第二章没有用户地址空间隔离。RV64 保留原有 UTF-8 解码失败时的 panic 行为。
- 归纳定理覆盖有限交互的安全性质。应用可以无限执行或反复 write，因而没有无条件的整批终止结论。
