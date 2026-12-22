# 第六章验证说明

[构建与运行](../README.md) · [共享内核](../os/src/kernel/) · [HAL](../os/src/hal/) · [easy-fs 共享算法](../easy-fs/src/verified/) · [RV64 平台](../os/src/platform/) · [验证平台](platform/)

## 从入口到文件系统调用

```text
       os/src/main.rs                     verification/main.rt
       Rv64::at_boot()                    Model::at_boot()
              │                                  │
              └────────────────┬─────────────────┘
                        kernel::boot::run
                  BSS、日志、堆、内核页表
                  Trap、定时器、挂载、创建 initproc、同步栈
              ┌────────────────┴─────────────────┐
       platform::start                    platform::start
       idle → ch6b_initproc               首次调度与用户态恢复
       fork → exec(ch6b_user_shell)
       ECALL → trap_handler → 文件系统调用
```

[boot.rs](../os/src/kernel/boot.rs) 约束启动顺序。部署时 [fs.rs](../os/src/platform/fs.rs) 打开 easy-fs 根目录并列出应用，initproc、exec 和 spawn 都按名称读出 ELF。验证时 [Model::mount](platform/mod.rt) 调用共享块读逻辑，观察第 0 扇区的一个字节，并检查 16 MiB 磁盘的分区计算。[main.rt](main.rt) 在首次恢复后结束。后续 Trap、系统调用和设备交互由函数契约、[组合检查](properties/) 与 AnTT 状态迁移关系覆盖。

## 哪些 Rust 代码参与验证

[run.py](run.py) 从本地 `main:tools` 取得公用驱动，提取以下三个目录，将带 `//@` 标注的 Rust 转换为 `.rt`。部署时 Rust 直接编译这些源码。验证时加入手写的 [platform/](platform/)、[properties/](properties/)、[specs/](specs/) 和 [proofs/](proofs/)。

| 源码 | 共享逻辑与接口 |
| --- | --- |
| [os/src/kernel/](../os/src/kernel/) | 启动、Trap、调度、进程、Sv39，以及 [fs/](../os/src/kernel/fs/) 的描述符、路径、读写、标准流、fstat 和 [block.rs](../os/src/kernel/block.rs) 的队列逻辑 |
| [os/src/hal/](../os/src/hal/) | [fs.rs](../os/src/hal/fs.rs) 约束描述符表和路径复制，[walk.rs](../os/src/hal/walk.rs) 约束页表与用户内存，[block.rs](../os/src/hal/block.rs) 规定提交、等待、取回的前后条件 |
| [easy-fs/src/verified/](../easy-fs/src/verified/) | `bitmap.rs`、`layout.rs`、`inode.rs`、`cache.rs`、`directory.rs`、`vfs.rs`。内核与宿主打包器共用这些算法，具体块缓存、磁盘结构和锁由 easy-fs 外层实现 |

## 文件与设备的性质

- **C6.1 位图**　[bitmap.rs](../easy-fs/src/verified/bitmap.rs) 在有效范围内选择首个空位，分配和归还只改变目标位。[Storage.antt](proofs/Storage.antt) 证明分配、释放保持占用与引用关系。
- **C6.2 文件数据与索引**　[布局](../easy-fs/src/verified/layout.rs) 覆盖 27 个直接块、一级和二级间接块。合法状态下，每个已引用扇区只属于一个 inode 的一个数据或索引位置。清空只释放指定区间。缓存填充、写回和干净块淘汰保持逻辑字节，脏数据在写回前可与磁盘不同。
- **C6.3 目录和硬链接**　[Directory.antt](proofs/Directory.antt) 在有限且无重复的名字集合上证明 `nlink` 等于指向该 inode 的目录项数。单个名字为 1 至 27 字节，排除斜杠、内嵌 NUL、`.` 和 `..`。删除一个别名保留其他别名。最后一次 unlink 先更新本次挂载的 inode 代次，再释放块和 inode。即使编号复用，旧描述符的 read、write、fstat 仍返回 -1。
- **C6.4 打开与偏移**　[open.rs](../os/src/kernel/fs/open.rs) 处理路径和标志。独立 open 各自从偏移 0 开始。对已有文件指定 CREATE 或 TRUNC 会清空内容，保留 inode 和已有偏移。[读写](../os/src/kernel/fs/inode.rs) 按实际传输量推进，偏移超过 EOF 时读出 0 字节。
- **C6.5 描述符与进程**　[fd.rs](../os/src/kernel/fs/fd.rs) 分配最小空闲槽，关闭时只释放指定槽。fork 复制表并共享打开文件的偏移，exec 保留表，spawn 从标准流开始，退出清表。read、write 和 [80 字节的 fstat](../os/src/kernel/fs/stat.rs) 先检查完整用户区间，再按页传输。第二页权限不足时，首段和偏移均保持原值。
- **VirtIO 与 DMA**　[Queue 模型](platform/block/mod.rt) 每次只允许一条 512 字节请求在途。[Device.antt](proofs/Device.antt) 证明匹配完成前禁止复用缓冲区，读写只影响指定范围。当内核始终独占 BSS 中的三页 DMA 区，且用户页表满足帧归属条件时，设备写入与用户可访问内存隔离。[RV64 驱动](../os/src/platform/drivers/block.rs) 负责 MMIO、内存屏障和实际轮询。

## 系统性质与边界

S5 关注文件身份与偏移。[Files 规格](specs/Files.antt) 区分描述符槽、打开对象和 inode。[Files 证明](proofs/Files.antt) 检查独立打开、共享偏移、旧句柄拒绝及逐字节读写效果。

[IoSystem.antt](proofs/IoSystem.antt) 的 `Run` 允许内核事件与文件操作交错出现。从合法初态出发，`projections` 在同一条有限轨迹上导出[进程、调度与地址空间的 Trace](proofs/System.antt)、目录迁移序列和描述符表不变量。成功传输的前提包括当前进程持有有效描述符，代次和权限匹配，当前用户页表能翻译整个缓冲区。

`io_byte` 从按页预检得到任意传输字节的物理页归属、DMA 隔离和文件字节效果，所有共享该打开对象的 FD 观察到相同的偏移变化。`never_rebind` 证明末链接删除后，任意后续合法轨迹都无法让旧打开对象重新生效。`data_sector` 在适配器提供索引映射时，将该字节关联到唯一占用的物理扇区。

证明依赖单 hart 下的互斥、稳定的页表视图、合法磁盘布局、资源充足及设备按契约完成请求。实际引用计数、锁、裸指针、ELF 和磁盘结构解析、汇编、CSR 与 MMIO 属于平台边界。尚未证明整个 RV64 内核的每条执行都符合上述轨迹，也未覆盖磁盘耗尽、掉电或崩溃恢复。

## 复现

在 `os/` 执行 `make mir` 可查看 `target/verification/preview/src/` 及前端 MIR。`make verify` 依次运行 `contracts`、`theorem`、`typing`、`verdict --mir`，要求正式产物 `target/verification/verified/ch6.mir` 非空且无额外公理。

- `make check` 执行正式验证、95 项变异检查、[60 项宿主测试](tests.rs)，另运行 easy-fs 和 easy-fs-fuse 的 Rust 测试。[QEMU 对照](qemu.py) 给 `ch6` 和当前内核各一份相同镜像的可写副本，分别检查 24 和 53 个 ELF 的目录、shell 命令和子测试退出码。
- [进程探针](rv64_process.rs) 与[文件探针](rv64_files.rs) 只加入临时用户副本。文件探针覆盖跨进程偏移、旧描述符失效、残缺 ELF 拒绝、截断后写入空洞、跨页访问和 284 块读写。删除文件后核对 inode 与数据块位图。
- GDB 检查单独运行。[check-bss](bss_gdb.py) 检查启动内存，[check-trap](trap_gdb.py) 检查 idle 交接和 exec 更换用户根，[check-block](block_gdb.py) 检查真实页表、队列描述符、完成状态与一次读写的 512 字节内容。观测结果只针对当次 QEMU 执行。
