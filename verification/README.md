# 第五章验证说明

[运行命令](../README.md) · [共享内核](../os/src/kernel/) · [HAL](../os/src/hal/) · [RV64 平台](../os/src/platform/) · [验证平台](platform/)

第五章把启动时预先装入的任务改为按需创建的进程。最重要的检查发生在恢复用户态时。即使进程曾经挂起、替换镜像，或某个 PID 已被回收复用，当前用户访问仍须归属正在运行的那个进程的当前镜像。

## 从启动到第一次返回用户态

```text
     os/src/main.rs                    verification/main.rt
     Rv64::at_boot()                   Model::at_boot()
            │                                  │
            └────────────────┬─────────────────┘
                       kernel::boot::run
                 清 BSS → 日志 → 堆和内核页表
                 创建 initproc → 同步栈 → Trap
            ┌────────────────┴─────────────────┐
     platform::start                    platform::start
     定时器、应用目录、run_tasks         定时器、首次 fetch 与恢复模型
            │                                  │
     idle → initproc                    PID 0，stride 0 → 4096
            │
     fork → exec(shell) → read
```

[boot.rs](../os/src/kernel/boot.rs) 约束启动顺序。实际镜像来自按名称排列的 ELF 目录，初始只加载 `ch5b_initproc`。验证入口 [main.rt](main.rt) 在 [platform::start](platform/mod.rt) 检查首次选择和一个初始用户现场。后续用户程序和中断由环境驱动，证明不要求从 `main.rt` 跑完 shell。

发生 Trap 时，部署路径的 [trap_handler](../os/src/platform/trap/mod.rs) 使用 [trap.rs](../os/src/kernel/trap.rs) 的共享决定。ECALL 先将 `sepc` 前移 4，系统调用结束后重新取得当前 Trap 页写入返回值，因而 exec 可以更换用户根和 Trap 页。时钟到期时重设定时器并挂起。访存或取指故障以 -2 退出，非法指令以 -3 退出。PID 0 退出保留原版完成 panic。

验证侧的 [delivered 和 checked_restore](properties/switch.rt) 分别检查 Trap 交付与恢复所需的页表、寄存器和元数据。挂起时先从进程栈切回启动栈上的 idle，下一次调度再从 idle 切到选中者。idle 没有 PID。可重新选中原进程，也可在中间调度其他进程。[Switch.antt](proofs/Switch.antt) 的 `Waiting`、`continuation` 描述保存后一直未被选中的续点，在再次选中时按原值恢复。

## 共享代码与六项规格

| 项目 | 共享实现与验证内容 | 证明入口 |
| --- | --- | --- |
| C5.1 fork | [frames.rs](../os/src/kernel/mm/frames.rs) 的 `duplicate` 和 `copy_page` 检查私有帧分离和按字节复制。子进程沿用已前移的 PC，改用自己的内核栈，返回 0。父进程返回子 PID。先登记父子关系，再入队一次。 | [进程组合](properties/process.rt) · [页复制](properties/frames.rt) |
| C5.2 exec 与 spawn | [syscall.rs](../os/src/kernel/syscall.rs) 按候选名长度逐字节检查读权限，比较到 NUL。查找失败返回 -1。spawn 初始化新进程。exec 在新现场准备好后整体切换镜像，再退役旧镜像，保留 PID。 | [进程契约](../os/src/kernel/process.rs) · [镜像切换](platform/process.rt) |
| C5.3 调度 | [task.rs](../os/src/kernel/task.rs) 选择最早的最小 stride，移除该项并只给它加 `65536 / priority`。其余元素的身份、顺序和分值保持。空队列留在 idle。 | [Ready](../os/src/hal/sched.rs) · [调度模型](specs/Switch.antt) · [调度证明](proofs/Switch.antt) |
| C5.4 退出与接管 | [process.rs](../os/src/kernel/process.rs) 记录退出码，按序将子女交给 initproc，退出进程成为 Zombie。退出时回收私有数据页。PID 和内核栈保留至回收且最后一个强引用释放。 | [父子关系](specs/Process.antt) · [生命周期归纳](proofs/Process.antt) |
| C5.5 waitpid | `wait` 区分无匹配、仍在执行和首个匹配 Zombie。`write_exit` 检查全部 4 字节，`collect` 仅在写回成功后移除。无匹配返回 -1，尚无可回收者返回 -2。 | [等待与回收](properties/process.rt) · [跨页写回](properties/syscall.rt) |
| C5.6 映射失败 | `publish` 遇到失败撤销已安装前缀，取消暂存帧，不提交新段。`withdraw` 先清叶项，再同步和释放。部署侧对 mmap 和扩堆复用这条路径。 | [帧契约](../os/src/hal/frames.rs) · [帧与生命周期](proofs/Vm.antt) |

新建、fork 和 spawn 从 `stride=0, priority=16` 开始。优先级范围为 `2..=isize::MAX`，大于 65536 时步长为零。调度证明要求本次加法不溢出，允许零步长，不承诺无饥饿或长期比例公平。

## 进程、硬件与内存如何组合

- [Process.antt](specs/Process.antt) 的 `ProcessStep` 和 `ProcessSteps` 描述一次变化及有限序列。进程代次在创建时更新，镜像身份在创建和成功 exec 时更新。两者只存在于证明中。`invariant`、`adopted`、`once` 和 `reuse` 约束唯一父进程、孤儿接管、同一代至多回收一次和 PID 复用。
- [Hart.antt](specs/Hart.antt) 和 [Switch.antt](specs/Switch.antt) 描述单 hart 的两套现场、就绪队列、当前镜像、内核栈和用户根。PID 与内核栈号独立分配。每个内核栈 16 页，间隔 1 页。`Enumerates` 把队列次序和可选集合关联，`Protected` 限定可恢复的地址空间、跳板及私有 Trap 元数据。
- [Vm.antt](specs/Vm.antt) 的 `History` 允许先构造未发布的地址空间。退役后的镜像不可再次打开。`Represents` 把活动根的页表查询连接到逻辑帧归属。清叶和回收可以分步进行，物理帧号之后可被其他镜像使用。
- [System.antt](proofs/System.antt) 的 `Trace` 包含调度、内存、创建、换镜像、退出与回收。`project_trace` 从同一条合法有限轨迹导出 `ProcessSteps`、`Switches` 和 `History`，并保持进程与活动镜像的双向对应。`process_access` 在用户返回处给出唯一的存活进程、当前镜像及被访问帧的归属，保持页内偏移，排除特权帧和初态保留帧。`closed_never_runs` 排除已退役镜像重新执行。

## 相对 ch5 的调整与边界

- 成功 exec 将 `base_size`、`heap_bottom` 和 `program_brk` 一起重置到新用户栈顶。查找失败保留原镜像及原堆。
- 写回退出码失败返回 -1，保留 Zombie 供重试。时间戳写回也先检查完整区间。控制台按字节输出，允许 UTF-8 跨页。输入先检查一字节目标可写，再轮询 SBI。暂无输入时经 idle 让出，恢复后重新检查。
- `munmap` 仅允许完整匹配的匿名段。回滚涵盖本次叶映射和临时数据帧，可能留下新增的中间页表，回收栈次序也可能变化。
- 正式证明依赖合法初态、稳定的页表视图、资源充分的进程创建、单 hart 下互斥的内核操作、设备和切换契约。平台负责 ELF 解析、实际容器与引用计数、裸指针、汇编、CSR、TLB 和 SBI。未证明所有机器指令都精化为 `Trace`，也未证明外部输入一定到来。

## 复现

在 `os/` 执行 `make mir` 生成仅供检查的前端 MIR。`make dual` 同时构建部署内核并用本地 `main:tools` 提取 `hal/`、`kernel/`。驱动加入手写模型、规格和证明，依次运行 `contracts`、`theorem`、`typing`、`verdict --mir`。正式产物为 `target/verification/verified/ch5.mir`，驱动拒绝额外公理。

- `make check RCORE_CHECK_JOBS=8` 运行正式验证、变异检查、宿主测试和 [QEMU 对照](qemu.py)。两组各自共用相同的 19 或 43 个 ELF，核对命令、嵌套测试退出码、孤儿回收和 shell 恢复。
- [rv64_process.rs](rv64_process.rs) 和 [rv64_image.rs](rv64_image.rs) 只加入临时用户副本。检查子进程写隔离、跨页读写、失败后重试、PID 复用、扩堆冲突回滚、内存耗尽后的再次映射，以及同一目标经 spawn 和 exec 启动时的堆边界。
- `make check-bss` 和 `make check-trap` 分别在真实 RV64 镜像上检查 BSS 和交接现场。观察到的具体地址和次数只属于当次 QEMU 运行。
