//@ #![dialect(Rust)]
//! The live batch cursor. A dispatch and a trap each perform one transition.

use super::{
    exit, loader,
    trap::{self, TrapContext},
};
use crate::hal::batch::Launcher;
use crate::hal::{loader::Window, syscall::SyscallPort};

pub const WAITING: u8 = 0;
pub const RUNNING: u8 = 1;
const COMPLETE: u8 = 2;
const FAILED: u8 = 3;

/// The running application's id, when present, is next - 1.
pub struct Batch {
    pub total: u64,
    pub next: u64,
    pub phase: u8,
}

impl Batch {
    //@ #[total]
    pub fn new(total: u64) -> Self
//@ requires bounded { total ≤ 16 }
    //@ ensures count { result.total ≡ total }
    //@ ensures initial { specs.Initial result }
    {
        Self {
            total,
            next: 0,
            phase: WAITING,
        }
    }

    /// Return true only when a new context is ready to restore.
    //@ #[total]
    pub fn dispatch<P: Launcher>(&mut self, port: &mut P) -> bool
//@ requires valid { specs.Valid self.old }
    //@ requires waiting { self.old.phase ≡ specs.waiting }
    //@ requires table { P-Launcher.count port.old ≡ self.old.total }
    //@ requires loaded { P-Launcher.loads port.old ≡ self.old.next }
    //@ requires active { P-Launcher.sent port.old ≡ false }
    //@ ensures step { specs.Step self.old specs.dispatch self.new }
    //@ ensures table { P-Launcher.count port.new ≡ self.new.total }
    //@ ensures loaded { P-Launcher.loads port.new ≡ self.new.next }
    //@ ensures launch { result ≡ ltb self.old.next self.old.total }
    //@ ensures selected { result ≡ true → P-Launcher.last port.new ≡ self.old.next × P-Launcher.sent port.new ≡ false }
    //@ ensures prepared { result ≡ true → P-Launcher.synced port.new ≡ true × P-Launcher.pc port.new ≡ 0x80400000 × P-Launcher.sp port.new ≡ P-Launcher.stack port.old }
    //@ ensures shutdown { result ≡ false → P-Launcher.sent port.new ≡ true × P-Launcher.command port.new ≡ 0x5555 }
    {
        if self.next == self.total {
            self.phase = COMPLETE;
            port.complete(exit::exit_word(exit::SUCCESS));
            false
        } else {
            port.install(self.next);
            self.next += 1;
            self.phase = RUNNING;
            true
        }
    }

    /// A write resumes this application. Exit and the two kill actions retire it.
    //@ #[total]
    fn resolve(&mut self, action: u8)
    //@ requires valid { specs.Valid self.old }
    //@ requires running { self.old.phase ≡ specs.running }
    //@ requires known { action ≤ 6 }
    //@ ensures step { specs.Step self.old action self.new }
    {
        if action == trap::WRITE {
            self.phase = RUNNING;
        } else if action <= trap::ILLEGAL {
            self.phase = WAITING;
        } else {
            self.phase = FAILED;
        }
    }

    /// One user trap, including register changes, syscall effects and batch policy.
    //@ #[total]
    pub fn on_trap<P: SyscallPort>(
        &mut self,
        port: &mut P,
        cx: &mut TrapContext,
        cause: u64,
    ) -> u8
//@ requires valid { specs.Valid self.old }
    //@ requires running { self.old.phase ≡ specs.running }
    //@ requires idle { P-SyscallPort.event port.old ≡ specs.idle_event }
    //@ requires pc { cause ≡ 8 → cx.old.sepc + 4 < 2 ^ 64 }
    //@ ensures choice { result ≡ specs.trap_action cause cx.old.a7 cx.old.a0 }
    //@ ensures step { specs.Step self.old result self.new }
    //@ ensures frame { cx.new ≡ specs.trap_frame cx.old cause result }
    //@ ensures effects { P-SyscallPort.event port.new ≡ specs.syscall_event result cx.old.a0 cx.old.a1 cx.old.a2 }
    {
        let action = trap::handle(port, cx, cause);
        self.resolve(action);
        action
    }
}

/// The assembly adapter receives a fresh frame only after instruction synchronization.
//@ #[total]
pub fn prepare<P: Window>(port: &mut P, len: u64, sp: u64, status: u64) -> TrapContext
//@ requires fits { len ≤ 0x20000 }
//@ requires image { P-Window.size port.old ≡ len }
//@ requires fresh { P-Window.cleared port.old ≡ 0 × P-Window.copied port.old ≡ 0 × P-Window.fenced port.old ≡ false }
//@ ensures memory { P-Window.byte port.new ≡ specs.loaded len (P-Window.watch port.old) (P-Window.source port.old) (P-Window.byte port.old) }
//@ ensures synced { P-Window.fenced port.new ≡ true }
//@ ensures user { result.sstatus ≡ bit_and status 0xffff_ffff_ffff_feff }
//@ ensures start { result.sepc ≡ 0x80400000 × result.sp ≡ sp }
{
    loader::load(port, len);
    TrapContext::app_init_context(loader::APP_BASE, sp, status)
}
