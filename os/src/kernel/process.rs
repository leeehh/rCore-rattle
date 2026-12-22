//@ #![dialect(Rust)]
//! Shared lifecycle policy. The privileged adapters hold the actual TCBs.

use crate::hal::process::{Children, Departure, Publication, Reap};
use crate::kernel::trap::TrapContext;

/// Both PID and kernel stack allocators recycle independently, most recent
/// first. A head of u64::MAX means that this allocator has no free IDs.
//@ #[total]
pub fn allocate(cursor: u64, head: u64) -> (u64, u64)
//@ requires available { cursor < 0xffffffffffffffff }
//@ requires stack { head ≡ 0xffffffffffffffff ⊎ head < cursor }
//@ ensures choice { result.0 ≡ cond (ltb head 0xffffffffffffffff) head cursor }
//@ ensures next { result.1 ≡ cond (eqb head 0xffffffffffffffff) (cursor + 1) cursor }
//@ ensures held { result.0 < result.1 }
{
    if head == 0xffff_ffff_ffff_ffff {
        (cursor, cursor + 1)
    } else {
        (head, cursor)
    }
}

//@ #[total]
pub fn releasable(cursor: u64, id: u64, recycled: bool) -> bool
//@ ensures held { (result ≡ true) ↔ (id < cursor × recycled ≡ false) }
{
    id < cursor && !recycled
}

/// These fields are reset together even on exec, regardless of the old heap.
//@ #[total]
pub fn image(user_sp: u64) -> (u64, u64, u64)
//@ ensures empty_heap { result.0 ≡ user_sp × result.1 ≡ user_sp × result.2 ≡ user_sp }
{
    (user_sp, user_sp, user_sp)
}

/// Initial stride and priority for init, spawn, and fork. Exec preserves both.
//@ #[total]
pub fn defaults() -> (u64, u64)
//@ ensures initial { result.0 ≡ 0 × result.1 ≡ 16 }
{
    (0, 16)
}

/// Keep the advanced PC and user registers from the deep copy. The
/// child has a different kernel stack and receives zero in a0.
//@ #[total]
pub fn fork_frame(frame: &mut TrapContext, kernel_sp: u64)
//@ ensures child { frame.new ≡ specs.process.forked frame.old kernel_sp }
{
    frame.kernel_sp = kernel_sp;
    frame.a0 = 0;
}

/// An initialized child becomes runnable only after registration.
//@ #[total]
pub fn publish<P: Publication>(port: &mut P)
//@ requires private { P-Publication.linked port.old ≡ false × P-Publication.member port.old ≡ false × P-Publication.queued port.old ≡ 0 }
//@ ensures ready { P-Publication.linked port.new ≡ true × P-Publication.member port.new ≡ true × P-Publication.queued port.new ≡ 1 }
{
    port.link();
    port.enqueue();
}

/// Exit the current process. PID zero instead takes the completion panic.
/// PID and kernel stack are still held by the zombie after this sequence.
//@ #[total]
pub fn exit<P: Departure>(port: &mut P, pid: u64, count: u64, code: u32) -> bool
//@ requires active { P-Departure.phase port.old ≡ 0 × P-Departure.total port.old ≡ count }
//@ ensures ordinary { (result ≡ true) ↔ (0 < pid) }
//@ ensures init { pid ≡ 0 → port.new ≡ port.old }
//@ ensures dead { result ≡ true → P-Departure.phase port.new ≡ 3 × P-Departure.status port.new ≡ code }
//@ ensures family { result ≡ true → P-Departure.adopted port.new ≡ ltb (P-Departure.watch port.old) count }
//@ ensures adopted { result ≡ true → P-Departure.appended port.new ≡ count }
{
    if pid == 0 {
        return false;
    }
    port.zombie(code);
    let mut index = 0u64;
    while index < count {
        port.adopt(index);
        index += 1;
    }
    port.detach();
    port.recycle();
    true
}

/// The second component identifies a witness when the result is nonzero.
/// 0 = no match, 1 = live children only, 2 = first matching zombie.
//@ #[total]
pub fn wait<C: Children>(children: &C, len: u64, wanted: u64) -> (u8, u64)
//@ requires count { C-Children.count children.now ≡ len }
//@ ensures bounded { result.0 ≤ 2 × (0 < result.0 → result.1 < len) }
//@ ensures absent { result.0 ≡ 0 → specs.process.Absent (C-Children.entries children.now) wanted len }
//@ ensures live { result.0 ≡ 1 → specs.process.Match (C-Children.entries children.now) wanted result.1 × specs.process.Skipped (C-Children.entries children.now) wanted len }
//@ ensures first { result.0 ≡ 2 → specs.process.Zombie (C-Children.entries children.now) wanted result.1 × specs.process.Skipped (C-Children.entries children.now) wanted result.1 }
{
    let mut index = 0u64;
    let mut found = len;
    while index < len {
        let child = children.child(index);
        if wanted == 0xffff_ffff_ffff_ffff || wanted == child.0 {
            if child.1 {
                return (2, index);
            }
            found = index;
        }
        index += 1;
    }
    if found == len {
        (0, len)
    } else {
        (1, found)
    }
}

/// Only remove the child after all four exit-code bytes have been copied.
//@ #[total]
pub fn collect<R: Reap>(port: &mut R, index: u64, code: u32) -> bool
//@ requires found { R-Reap.chosen port.old ≡ index × R-Reap.gone port.old ≡ false × R-Reap.copied port.old ≡ false }
//@ ensures permission { result ≡ R-Reap.writable port.old }
//@ ensures denied { result ≡ false → port.new ≡ port.old }
//@ ensures committed { result ≡ true → R-Reap.gone port.new ≡ true × R-Reap.copied port.new ≡ true × R-Reap.status port.new ≡ code }
{
    if !port.write(code) {
        return false;
    }
    port.remove(index);
    true
}

/// Replace a fully loaded image under the kernel root. The old user
/// root can be retired only after the complete new TCB has been installed.
//@ #[total]
pub fn exec<E: crate::hal::process::Exec>(
    port: &mut E,
    entry: u64,
    top: u64,
    user_sp: u64,
    argc: u64,
    argv: u64,
    status: u64,
    kernel_satp: u64,
    kernel_sp: u64,
    handler: u64,
) -> u64
//@ requires loaded { E-Exec.phase port.old ≡ 0 }
//@ requires roots { (E-Exec.active port.old).0 ≢ (E-Exec.staged port.old).0 }
//@ requires traps { (E-Exec.active port.old).1 ≢ (E-Exec.staged port.old).1 }
//@ ensures replaced { E-Exec.phase port.new ≡ 3 × E-Exec.active port.new ≡ E-Exec.staged port.old }
//@ ensures identity { E-Exec.process_id port.new ≡ E-Exec.process_id port.old }
//@ ensures reset { E-Exec.heap port.new ≡ (top, top, top) }
//@ ensures entry { E-Exec.user port.new ≡ (entry, user_sp, argc, argv) }
//@ ensures writeback { result ≡ argc }
//@ ensures kernel { E-Exec.supervisor port.new ≡ (kernel_satp, kernel_sp, handler) }
{
    let fields = image(top);
    let mut frame = TrapContext::initial(entry, user_sp, status, kernel_satp, kernel_sp, handler);
    frame.a0 = argc;
    frame.a1 = argv;
    port.seed(frame);
    port.commit(fields.0, fields.1, fields.2);
    port.retire();
    argc
}
