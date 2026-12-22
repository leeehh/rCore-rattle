# 第九章验证

在 `rCore/os/` 运行 `make dual`。默认从本地 `main` 分支读取 `tools/`，需要 `rattle` 在 PATH 中。Rattle 源码和已构建的 AnTT 逻辑默认位于相邻的 `rattle/rattle/`，也可用 `RATTLE_ROOT` 指定目录。`RCORE_TOOLS` 可指定包含 `rs2rt/` 和 `verification/` 的本地工具目录。`OFFLINE=1` 适用于工具和依赖均已准备好的环境。

`make mir` 只运行前端。`make verify` 依次运行 `contracts`、`theorem`、`typing` 和 `verdict --mir`，检查 MIR 非空且没有额外公理文件。两种产物分别保存在 `os/target/verification/preview/` 和 `os/target/verification/verified/`。构建目录中的 `src/` 可查看提取后的 `.rt`。

## 执行路径

```text
os/src/main.rs                         verification/main.rt
Rv64::at_boot(dtb_pa)                  Model::at_boot()
            └──────────────┬──────────────┘
                     kernel::boot::run
            ┌──────────────┴──────────────┐
os/src/platform/                       verification/platform/
task::run_tasks                        首个线程的入队和出队
            │
__alltraps / __alltraps_k  ──► kernel::trap::dispatch
            │                    │
            │           hal::trap::Interrupts
            │                    │
       ECALL、时钟、PLIC      分别验证各函数契约
```

- `os/src/hal/`、`os/src/kernel/` 和 `easy-fs/src/verified/` 中的 `//@` 注释还原为 Rattle 标注。部署侧用 Rust 的同一份函数实现。`os/src/platform/` 负责设备访问、调度和汇编边界。
- `platform/` 提供验证侧 HAL 实例。`properties/` 把多个已检查的函数连接起来。`specs/` 定义抽象状态和关系，`proofs/` 提供循环不变量和归纳证明。
- `main.rt` 检查到第一次调度。后续中断由硬件触发，验证器单独检查 `dispatch`、`service`、`transfer` 等实现。`Run` 只包含满足迁移前提的有限执行。

## 规格与证据

| 编号 | 共享实现 | 检查重点 |
| --- | --- | --- |
| C9.1 | `boot.rs`、`bss.rs` | BSS 清零，先读设备树再切换地址空间，挂载和加载 initproc 后才允许异步 I/O |
| C9.2 | `trap.rs`、`timer.rs`、`syscall.rs` | U/S 分流，内核中断无抢占，三参数 ECALL 和 34 个调用号，嵌套关中断，固定时间快照的到期唤醒 |
| C9.3 | `interrupt.rs` | 先配置阈值和四个源再开放外部中断。对已知 IRQ 依次 claim、分派和同号 complete，未知源交回 panic 路径 |
| C9.4 | `dma.rs` | 连续帧分配的严格上界、降序页号、物理基址和升序释放 |
| C9.5 | `block.rs` | 同步与异步分支、五条固定描述符链、等待登记、释放锁、切换和 token 通知 |
| C9.6 | `input.rs`、`fifo.rs` | UART 和输入队列、键盘优先、16/16/32 位编码、非空批次通知 |
| C9.7 | `gpu.rs`、`mm/` | 显存线性映射、Sv39 地址和权限、共享页免复制与刷新 |
| C9.8 | `net/mod.rs` | 按远端 IPv4、本地端口、远端端口找首个匹配项，消费一次监听登记 |
| C9.9 | `net/mod.rs`、`fifo.rs` | TCP 标志分流、目标队列顺序及分段读的前缀截取 |

`task.rs`、`fs/`、`sync.rs` 与 easy-fs 的共享实现还检查线程栈与 Trap 页布局、等待回收、最小可用 FD、管道环形缓冲、同步交接、位图、缓存和 inode 索引。第九章保留其独立 ABI 和文件系统格式。

| 系统性质 | AnTT 证明 | 范围 |
| --- | --- | --- |
| S10 | [Trap.antt](proofs/Trap.antt) | 两个调度点之间，合法的嵌套屏蔽与内核中断保持执行者和现场，平衡退出恢复 SIE |
| S11 | [Block.antt](proofs/Block.antt) | 活动请求独占 token，完成通知找到登记的线程。允许先唤醒后切换。旧请求恢复前仍保留缓冲区 |
| S12 | [Input.antt](proofs/Input.antt)、[Net.antt](proofs/Net.antt) | 单个输入队列及单次套接字生命周期内的 FIFO 顺序和目标匹配。重用槽位会重置历史 |

证明依赖单 hart、合法内存与 DMA 生存期、设备和驱动遵守 HAL、调度与中断的原子区间及正确的报文解码。未证明设备一定完成、线程一定恢复、完整 TCP 协议、汇编指令语义或两条编译路径的机器码等价性。

## 复现

```sh
cd os
make check-host
make check-qemu
make check-bss check-trap check-block
```

`check-host` 要求每个变异命中指定的失败目标，并取得反例或实际失败的 Rust 测试。可用 `RCORE_CHECK_JOBS` 调整并发。`check-qemu` 从本地 `ch9` 或 `origin/ch9` 导出参考内核，为两个内核复制同一份测试镜像和交互镜像，核对 59 个应用、43 次用户测试、键鼠、画面和网络。UDP 使用 `127.0.0.1:26099`，HTTP 使用动态本地端口。仅检查交互设备可在 `rCore/` 执行 `python3 -B verification/qemu.py --devices-only`。

三项 GDB 检查在私有磁盘副本上运行。`check-bss` 对照两端哨兵和完整清零区间，`check-trap` 检查 37 字用户帧、34 字内核帧、页表和返回现场，`check-block` 检查异步读写的描述符、响应、唤醒对象与 512 字节数据。它们只覆盖实际观察到的执行。
