# ch1 双编译与验证记录

从 `rCore/os/` 执行。部署只需要 [内核依赖](../README.md)，验证另需同一工作区已完成自举的 Rattle 和本地 `main` 分支中的 `rs2rt`。

```sh
make run
make run LOG=TRACE
make mir
make dual
make check
```

## 两条构建路径

- `make run` 让 Cargo 直接编译 [共享 Rust 模块](../os/src/shared/mod.rs) 和 RV64 平台代码，通过 RustSBI 在 QEMU virt 上执行。内核入口为 `0x80200000`，部署输入在 `target/riscv64gc-unknown-none-elf/release/os.bin`。
- `make mir` 将同一共享目录中的独立行 `//@` 转为 Rattle 标注，输出 `target/verification/preview/ch1.mir`。这条快速路径不调用证明器。
- `make verify` 重新生成源码，执行 `contracts → theorem → typing → verdict --mir`。最终产物是 `target/verification/verified/ch1.mir`。同目录保留生成的 `src/`、规格接口、定理和类型检查结果。每次重建都会清空该目录。
- `make dual` 执行 `build` 和 `verify`。`make check` 运行正式验证、反例、宿主测试和 QEMU 回归。

[构建脚本](run.py) 用 `git archive` 读取本地 `main:tools/rs2rt`，在临时目录编译宿主工具，无需切分支。也可用 `RS2RT` 指向已编译的工具。`RATTLE` 默认取 `PATH` 中的 `rattle`，`RATTLE_ROOT` 默认指向工作区的 `rattle/rattle`。脚本按上游 Linux 逻辑库清单传入 AnTT 库，缺少预构建逻辑时调用 `bazel build //bazel:checked_linux_logic`。

## 证明覆盖

[验证入口](main.rt) 将 `shared/mod.rs` 对应的生成文件挂载为 `shared.rt`，其余子模块保持层级。函数的 `#[total]` 和契约覆盖各自的全部参数，入口另对组合调用和具体边界值执行 `prove!`。三个模块共用 [AnTT 证明](proofs/Lib.antt)。

| 规格 | RV64 调用路径 | 已检查的性质 |
| --- | --- | --- |
| C1.1 [退出编码](../os/src/shared/exit.rs) | `rust_main` 或 panic → `board::exit` → `exit_word` → 设备写入 | 任意 `u32` 的普通编码低 16 位为 `0x3333`，高 16 位取输入低 16 位。成功、已编码的状态 1 和重置命令原样通过 |
| C1.2 [清零范围](../os/src/shared/bss.rs) | `clear_bss` → `clear_len` 和 `byte_at` → `write_volatile` | 任意 `u64` 端点下，有效偏移与半开区间地址一一对应。倒序或空区间长度为零。越界偏移返回终点，调用者只遍历有效偏移 |
| C1.3 [启动计划](../os/src/shared/boot.rs) | `rust_main` 按序解释 `plan`，`KernelLog::enabled` 调用 `enabled` | 动作列表与 [独立规格](specs/Lib.antt) 相等，固定每一步的顺序和次数，正常退出值为 `0x5555`。日志可见性等价于级别不超过阈值 |

验证程序使用 x86-64 Linux 目标。为支持 Rust 方言的检查算术，入口提供最小的语言项，用 Rattle 的 `abort` 原语实现运算失败路径，并在 AnTT 中证明其契约。正式流程未使用 `--unproved`、`--sliced`、`--only` 或额外公理，未产生附加公理清单。失败处理证明改编自 Rattle 的 `library/core/proofs/Process.antt`，版权归 Anthropic PBC，见 [Apache 2.0 许可证](proofs/LICENSE)。

## 复现与反例

本机对照了本地 `ch1` 与 `ch1-rattle`。默认仅打印内核问候。TRACE 下依次看到 text、rodata、data、boot_stack、bss，颜色和地址一致。参考版和本版的启动栈均为 `[0x80204000, 0x80214000)`，BSS 为 `[0x80214000, 0x80215000)`。具体地址随链接布局变化，回归测试从当次 ELF 读取符号。

- [宿主测试](tests.rs) 覆盖三个高半字下全部低半字、清零窗口和极值、启动顺序与日志阈值。
- [QEMU 测试](qemu.py) 检查五级日志、未知值和关闭日志。每次正常启动都由设备跟踪观察到对 `0x100000` 的一次 32 位写入，值为 `0x5555`，退出状态为 0。临时内核在问候处触发 panic，输出故障位置和消息，写入 `0x13333`，退出状态为 1。
- 本次另用 GDB 在默认构建进入 `rust_main` 时观察到 `sp = 0x80214000`，预填非零 BSS，清零循环结束时 4096 字节全零。检查了循环执行前后的栈顶 64 字节与 `ebss` 处哨兵，均未改变。这项检查未纳入 `make check`。

反例保持规格和证明文件不变，只在临时副本中改动实现。`make check` 要求 `contracts` 成功，随后 `theorem` 在对应目标报告反例。

| 改动 | 目标 | 见证 |
| --- | --- | --- |
| 将低位标志改为 `0x3334` | `returns-clause-low` | 输入 0，得到 `0x3334` |
| 有序区间长度减一 | `returns-clause-ordered` | 区间 `[0, 1)` 应有一个字节 |
| 对调清 BSS 与初始化日志 | `returns-clause-order` | 第一个动作成为 `InitLog` |

## 仍依赖的平台条件

证明覆盖共享决策和验证程序的 MIR。实际单核启动依赖 RustSBI、链接布局、入口汇编、栈的可用性和 BSS 的独占写权限。平台循环是否逐次执行动作、SBI 输出、日志库、设备的 MMIO 行为及 panic 路径通过代码审查和运行测试核对。尚未形式化证明这些效果，也未证明 Rust 2021 编译到 RV64 的机器码与 Rattle Rust 方言在全部行为上等价。
