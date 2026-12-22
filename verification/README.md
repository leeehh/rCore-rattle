# 第八章验证说明

[构建与运行](../README.md) · [共享内核](../os/src/kernel/) · [HAL](../os/src/hal/) · [RV64 平台](../os/src/platform/) · [验证平台](platform/)

## 从入口到第一次调度

```text
       os/src/main.rs                      verification/main.rt
       Rv64::at_boot()                     Model::at_boot()
              │                                   │
              └────────────────┬──────────────────┘
                        kernel::boot::run
                    清 BSS、日志、堆和内核页表
                Trap、定时器、挂载、创建 init、同步栈
              ┌────────────────┴──────────────────┐
       platform::start                     platform::start
       idle → ch8b_initproc                选择首线程、恢复用户态
       fork → exec(ch7b_user_shell)        main.rt 返回
```

[main.rt](main.rt) 走到首次用户态交接。[验证平台](platform/mod.rt) 用第 0 扇区的一次读取和磁盘几何计算检查挂载路径，给出一个已发布的初始线程。后续用户程序会触发 ECALL、故障或时钟 Trap。这些入口各有契约，另由 [properties/](properties/) 和 AnTT 中的有限执行轨迹检查组合性质。

[run.py](run.py) 从本地 `main:tools` 读取公用工具。下列三个目录的 Rust 源码经 `rs2rt` 转为 `.rt`，部署时直接由 rustc 编译。

| 共享源码 | 内容 |
| --- | --- |
| [os/src/kernel/](../os/src/kernel/) | 启动、Trap、线程状态、调度、时间、同步、检测、进程、内存、系统调用分发、管道和块设备算法 |
| [os/src/hal/](../os/src/hal/) | 页表、内存、就绪队列、定时堆、同步队列、检测快照、文件和设备等操作的契约 |
| [easy-fs/src/verified/](../easy-fs/src/verified/) | 位图、块寻址、inode、缓存、目录和 VFS 算法。第八章磁盘 inode 有 28 个直接块指针，打包器也使用这一布局 |

[os/src/platform/](../os/src/platform/) 持有真正的 PCB、TCB、容器、`Arc`、页表和寄存器。验证侧的 [platform/](platform/) 提供满足接口的实现。[specs/](specs/) 定义关系和不变量，[proofs/Lib.antt](proofs/Lib.antt) 汇集证明。生成目录只在构建时把 `mod.rt` 展开为同名模块文件。

## 从线程创建到唤醒

1. [thread.rs](../os/src/platform/syscall/thread.rs) 分配进程内 TID 和全局内核栈号。[task::stack](../os/src/kernel/task.rs) 按 TID 分隔 8 KiB 用户栈和 4 KiB 保护页。[trap::thread](../os/src/kernel/trap.rs) 写入入口、栈顶、参数和内核元数据，清除 SPP。[launch](properties/thread.rt) 把这些值跟到第一次恢复的 PC、SP、a0 和 sscratch。
2. [trap_handler](../os/src/platform/trap/mod.rs) 按完整 `scause` 分派。ECALL 使 `sepc` 加 4，系统调用返回后重新取当前 Trap 页写回 a0。时钟中断先重设期限，再唤醒到期线程，最后把当前线程放到 FIFO 尾部。处理完进程致命信号后，返回前检查页表和内核元数据。
3. [task.rs](../os/src/kernel/task.rs) 只允许 Ready 进入 Running。阻塞时不入队，唤醒只接受 Blocked，已退出的 TCB 不再接受调度。线程先回到 Ready，再次被选中后从原内核调用继续。`waittid` 用单独的消费标志区分槽状态与退出码，因而退出码为 `-1`、`-2` 的线程也只回收一次。
4. [Switch.antt](proofs/Switch.antt) 的 `siblings` 允许同一进程线程共用用户根，按 `sscratch = 0xffff_ffff_ffff_e000 − 4096 × tid` 区分各自的 Trap 页。受保护映射要求 Trap 页只允许内核读写。线程可以访问同一进程其他线程的用户栈。[System.antt](proofs/System.antt) 把活线程关联到所属进程的当前镜像。
5. 主线程退出时，[task/mod.rs](../os/src/platform/task/mod.rs) 撤销兄弟线程、取消定时登记、释放在途管道引用，再回收映射和描述符。当前内核栈保留到后续安全切换点。PID 0 主线程退出会向 QEMU `VIRT_TEST` 写入退出命令。

## 七组规格

| 编号 | 共享代码和证明 | 结论与前提 |
| --- | --- | --- |
| C8.1 | [task](../os/src/kernel/task.rs) · [thread](properties/thread.rt) · [Switch](proofs/Switch.antt) | FIFO 只取队首。线程初始现场正确。槽内等待自身或空槽返回 `-1`，未退出返回 `-2`，已退出取码清槽。 |
| C8.2 | [sync](../os/src/kernel/sync.rs) · [Sync](proofs/Sync.antt) | 假定非递归使用且由所有者释放。自旋型让出重试，阻塞型直接交接给队首，有限合法执行中至多一人拥有锁。 |
| C8.3 | [sync](properties/sync.rt) · [Sync](specs/Sync.antt) | 按 `2^63` 偏置表示有符号计数。在数值和队列容量范围内，等待人数等于负计数的绝对值或零。`up` 可以由其他线程发出。 |
| C8.4 | [Monitor](../os/src/hal/sync.rs) · [Sync](proofs/Sync.antt) | 放锁与登记之间无调度，空通知不积存，有等待者时通知队首。若该次等待返回，已重新获得关联锁。 |
| C8.5 | [deadlock](../os/src/kernel/deadlock.rs) · [Deadlock](proofs/Deadlock.antt) | 单类快照中每行至多请求一个单位。`is_safe` 终止，返回真当且仅当存在完整的可完成排列。 |
| C8.6 | [deadlock](properties/deadlock.rt) · [Deadlock](specs/Deadlock.antt) | 只接受开关值 0、1。开启须两类快照都安全。原请求槽为空时拒绝会清除试探项，返回 `-0xDEAD`，保持分配与可用量。 |
| C8.7 | [timer](../os/src/kernel/timer.rs) · [Alarms](../os/src/hal/timer.rs) | 固定一次毫秒快照。任意仍登记的到期项恰交付一次，未来项不动，已取消项不交付。同期限的顺序未指定。 |

### S8　调度与同步

[Threads.antt](proofs/Threads.antt) 的 `Run` 在同一条有限轨迹上观察调度和就绪队列，以及一把锁和一个信号量的操作。`safe` 证明每个前缀保持调度、互斥和计数不变量。`running` 证明运行者唯一、没有等待登记且不在就绪队列。`direct` 把获得锁的等待者与被唤醒的线程关联。`resumed` 证明未被取消的挂起线程重新调度时加载原先保存的 14 字内核现场。条件变量的队列顺序和定时登记分别由对象证明和 HAL 契约约束。

[Pipe.antt](proofs/Pipe.antt) 同时观察进程 FD 表与线程持有的临时端点。其他线程关闭或复用 FD 后，在途调用继续使用原来的管道。`discard_handle` 证明取消线程时释放它的在途引用，其余引用与环中数据保持不变。`cancelled_eof` 证明当退出清除了最后的写端引用后，正长度读取在环排空时才返回 EOF。底层 `Weak::strong_count`、TCB 和等待登记的对应依赖平台。

### S9　检测器快照

[Deadlock.antt](proofs/Deadlock.antt) 证明先完成任一合格行都保持完整排列的存在性。每成功完成一行，未完成行数严格减少，该行原分配只计入一次。每列工作量等于初始可用量与已完成行分配量之和。部署侧用私有 `u128` 工作向量扫描，实际申请在被接受后才会获取资源或进入等待队列。

互斥锁与信号量分开检测。条件变量恢复后重取锁直接登记请求，沿用参考实现的行为。这个结果不能排除跨类型环、绕过检测的重取锁互等或未来请求造成的死锁。

## 运行边界与回归

- TID 在退出时就归还，新的同号线程可以覆盖未回收的槽。越界 `waittid` 可 panic。`fork` 和 `exec` 保留 `tasks.len() == 1` 断言，即使已经等待所有工作线程，槽向量也可能仍长于 1。
- [syscall.rs](../os/src/kernel/syscall.rs) 识别 35 个调用号。`mmap`、`munmap`、`set_priority`、`spawn`、`fstat`、`linkat`、`unlinkat` 固定返回 `-1`。`kill` 接受信号位掩码。未支持的调用保留 panic。
- 在 `os/` 执行 `make verify`，正式流程为 `contracts → theorem → typing → verdict --mir`。产物为 `target/verification/verified/ch8.mir`，要求非空且无额外公理。`make mir` 只输出前端 MIR。
- `make check` 另运行 110 项反例、[78 项宿主测试](tests.rs)、easy-fs 与打包器测试。[QEMU 回归](qemu.py) 让两个内核各用同一磁盘的独立可写副本，核对 50 和 84 个 ELF 的目录、命令和 20、23 个子进程的名称与退出码。
- [IPC](rv64_ipc.rs)、[同步](rv64_sync.rs)、[在途管道](rv64_hold.rs) 和[线程](rv64_threads.rs) 程序只加入临时镜像。`rv64_threads blocked` 和 `rv64_hold cancel` 在当前内核单独检查进程回收与取消后的 EOF。`make check-pipe` 独立核对 1000 轮传输。
- [check-bss](bss_gdb.py)、[check-trap](trap_gdb.py) 和 [check-block](block_gdb.py) 观察 QEMU 内存、切换、页表、寄存器与 VirtIO DMA。模型依赖单 hart、内核不可抢占、有效映射、资源充足和设备遵循契约。真实汇编、引用计数和容器操作仍由平台保证。证明未覆盖任意机器执行、公平性或实时性。
