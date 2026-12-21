# 第四章验证

在 `os/` 执行 `make dual` 生成 RV64 内核和 `target/verification/verified/ch4.mir`。后者经过 Rattle 的 contracts、theorem、typing 和 verdict 阶段。部署内核仍由 rustc 构建，运行命令为 `make run`。

## 从两个入口读起

```text
os/src/main.rs                       verification/main.rt
    Rv64::at_boot()                     Model::at_boot()
            └─────────────┬─────────────────────┘
                   kernel::boot::run
               BSS、日志、堆、内核根、Trap
                          │
                   platform::start
             timer::init → boot::prepare
              逐个构造任务 → sfence.vma
                          │
                  首次切入任务 0
                          ↓
       U(i) → TrapIn(i) → K(i) → K(j) → TrapOut(j) → U(j)
```

[共享启动](../os/src/kernel/boot.rs) 在 HAL 契约下证明初始化顺序、任务数范围、按序安装和首切前同步。部署侧在首次访问任务管理器时实际解析每个 ELF。模型的 [start](platform/mod.rt) 用一组样例地址演示首次交接。后续 Trap 的现场和原因作为函数输入，由 [delivered、checked_restore](properties/switch.rt) 分别组合检查进入与返回，有限执行归纳位于 AnTT 证明文件中。

## 共享 Rust 和契约

`main:tools` 提取 [kernel](../os/src/kernel/) 和 [hal](../os/src/hal/) 的源码。函数签名旁的 `//@` 是验证入口。下表按一次地址空间的生命周期排列。

| 规格 | 实现和性质 | 证明内容 |
| --- | --- | --- |
| C4.1 | [walk.rs](../os/src/kernel/mm/walk.rs) | 规范地址往返、三级索引重组、4 KiB 页边界和偏移。 |
| C4.2 | [frames.rs](../os/src/kernel/mm/frames.rs) · [Frames.antt](proofs/Frames.antt) | 优先取回收栈顶，逐字节清零。满足初始栈约束的有限分配归还路径中，未归还的在用帧不会被再次发放。 |
| C4.3 | [pte.rs](../os/src/kernel/mm/pte.rs) · [Walk.antt](specs/Walk.antt) | PTE 编码和发布、拒绝覆盖、撤销、逐级查询、V/U 和请求位检查。软件权限和硬件叶项合法性分开定义。 |
| C4.7 | [elf.rs](../os/src/kernel/mm/elf.rs) · [elf.rt](properties/elf.rt) | 校验段次序与长度、可执行入口覆盖、U/R/W/X、逐页复制与尾部补零、保护间隔和栈顶计算。 |
| C4.4、C4.5 | [frames.rt](properties/frames.rt) · [循环不变量](proofs/Invariants.antt) | 区间预检、逐页发布、冲突前保持、失败时保留已装前缀、整段撤销、堆增长和收缩与 break 提交。 |
| C4.6 | [walk.rt](properties/walk.rt) · [syscall.rt](properties/syscall.rt) | 特定物理字节的读写效果、跨页时间写回、输出片段及源地址、计数先于分发。 |

## S2 与 S3

1. [Switch.antt](proofs/Switch.antt) 的 `user_execution` 对任意有限次调度交接证明最终任务仍有效。恢复的内核栈、活动用户根和 Trap 页都指向所选任务。依赖 `Protected` 和汇编的保存恢复契约。用户根下 `sscratch` 指向同一虚拟地址，独立性由各根实际查得的物理页号和归属保证。
2. [Vm.antt](specs/Vm.antt) 用 `VmStep` 表示申请、安装、清叶、释放或保持。[证明](proofs/Vm.antt) 的 `invariant` 对 `VmSteps` 归纳。`Valid` 要求用户有效叶项对应的物理帧归属于该任务及其 VPN。`unique_mapping` 排除不同用户槽同时映到同一个帧。
3. [Isolation.antt](proofs/Isolation.antt) 的 `current_access` 在同步后的活动根上组合上述结论。成功访问保留页内偏移，物理帧属于当前未退出任务，且不属于初态已保留的特权帧。`handler_access` 对内核代用户进行的软件查询给出对应的物理帧结论。硬件模型限定单 hart、Sv39 三级 4 KiB 页、MXR 关闭和硬件管理 A/D 位。

**证明边界**　`Represents` 要求抽象叶项与真实页表的查询结果对应。初态、合法的帧管理与映射迁移、同步和 HAL 读写契约是前提。模型采用按地址观察的 PTE、字节和帧归属视图。实际裸指针、容器与析构、ELF 解析器、SBI 和 RV64 汇编由[平台适配器](../os/src/platform/)实现。尚未机器证明每条 RV64 路径都满足上述精化前提，或两套编译器语义等价。

## 相对参考分支的变化

- 支持 1 至 64 个任务，每任务 500 个系统调用计数器。无任务时保留完成 panic。保留原版 12,500,000 的计时参数。
- 完整检查 `write` 的用户读权限，失败返回 -1。按页打印仍要求每个片段是合法 UTF-8。非空映射区间需要位于同一规范地址半区且避开 Trap 页、跳板。仅允许撤销完整且成功建立的匿名映射。清除叶项后再释放帧。
- `mmap` 或 `sbrk` 分配中途失败仍可能留有页和帧记录。堆扩展遇到已有映射时拒绝，失败保留原 break。初始 ELF 须按地址顺序装载、页对齐且入口可执行。
- `boot::prepare` 在内核栈映射完成后请求同步。每次返回先核实两个根下的跳板、私有 Trap 页权限及保存的内核元数据。

## 检查

- `make check RCORE_CHECK_JOBS=8` 运行正式验证、38 个指定证明目标的变异检查、27 项宿主测试和 [QEMU 回归](qemu.py)。每个变异必须使指定目标失败，并有求解器反例或实际 Rust 失败用例。
- QEMU 使用相同的用户 ELF 比对参考内核与本分支，分别运行 8、11、21 个应用。比较成功标记、用户异常 PC 和故障地址，允许时钟与输出顺序变化。[额外的 RV64 应用](rv64_buffer.rs) 只在临时副本构建，检查从 4090 偏移开始的 16 字节写回、末页只读拒绝、单任务让出和重新分配后清零。
- `make check-bss` 和 `make check-trap` 分别用 GDB 观察清零窗口、两侧保护区以及至少三个不同用户根的保存恢复、共享跳板、栈间隔和 Trap 页。它们是部署检查。
