//@ #![dialect(Rust)]
//! Per-process pending signals, control actions and one saved user frame.
use crate::kernel::trap::{self, TrapContext};

/// The sentinel 32 makes a backup unreachable until the next delivery.
pub struct Signals {
    pub pending: u32,
    pub blocked: u32,
    pub handlers: [u64; 32],
    pub masks: [u32; 32],
    pub active: u64,
    pub frozen: bool,
    pub killed: bool,
    pub backup: TrapContext,
}

/// Only signal actions take this restriction. Sending STOP or KILL is valid.
//@ #[total]
pub fn valid_action(sig: u64) -> bool
//@ ensures allowed { (result ≡ true) ↔ (sig < 32 × sig ≢ 9 × sig ≢ 19) }
{
    sig < 32 && sig != 9 && sig != 19
}

impl Signals {
    /// Initial process and spawn state.
    //@ #[total]
    pub fn new() -> Self
    //@ ensures empty { result.pending ≡ 0 × result.blocked ≡ 0 × result.active ≡ 32 }
    //@ ensures fresh { result.frozen ≡ false × result.killed ≡ false }
    //@ ensures table { result.handlers ≡ specs.signal.defaults 0 × result.masks ≡ specs.signal.defaults 40 }
    {
        Self {
            pending: 0,
            blocked: 0,
            handlers: [0; 32],
            masks: [40; 32],
            active: 32,
            frozen: false,
            killed: false,
            backup: TrapContext::initial(0, 0, 0, 0, 0, 0),
        }
    }

    /// Fork inherits the mask and disposition, never the parent's trap page.
    //@ #[total]
    pub fn fork(&self) -> Self
    //@ ensures empty { result.pending ≡ 0 × result.blocked ≡ self.now.blocked × result.active ≡ 32 }
    //@ ensures fresh { result.frozen ≡ false × result.killed ≡ false }
    //@ ensures table { result.handlers ≡ self.now.handlers × result.masks ≡ self.now.masks }
    {
        let mut child = Self::new();
        child.blocked = self.blocked;
        child.handlers = self.handlers;
        child.masks = self.masks;
        child
    }

    /// The old PC, handler addresses and private supervisor metadata are
    /// image-local. Pending signals and the process mask outlive the image.
    //@ #[total]
    pub fn exec(&mut self)
    //@ ensures fresh { self.new.active ≡ 32 × self.new.handlers ≡ specs.signal.defaults 0 × self.new.masks ≡ specs.signal.defaults 40 }
    //@ ensures process { self.new.pending ≡ self.old.pending × self.new.blocked ≡ self.old.blocked }
    //@ ensures control { self.new.frozen ≡ self.old.frozen × self.new.killed ≡ self.old.killed }
    {
        self.active = 32;
        self.handlers = [0; 32];
        self.masks = [40; 32];
        self.backup = TrapContext::initial(0, 0, 0, 0, 0, 0);
    }

    /// Range checking precedes the shift even for raw XLEN syscall inputs.
    //@ #[total]
    pub fn send(&mut self, sig: u64) -> bool
    //@ ensures accepted { (result ≡ true) ↔ (sig < 32 × bit_and self.old.pending (specs.signal.bit sig) ≡ 0) }
    //@ ensures queued { result ≡ true → self.new ≡ specs.signal.queued self.old sig }
    //@ ensures failure { result ≡ false → self.new ≡ self.old }
    {
        if sig >= 32 {
            return false;
        }
        let bit = 1u32 << sig;
        if self.pending & bit != 0 {
            return false;
        }
        self.pending |= bit;
        true
    }

    /// Repeated hardware exceptions coalesce into the same pending bit.
    //@ #[total]
    pub fn fault(&mut self, sig: u64)
    //@ requires valid { (sig ≡ 4) ⊎ (sig ≡ 11) }
    //@ ensures queued { self.new ≡ specs.signal.queued self.old sig }
    {
        self.pending |= 1u32 << sig;
    }

    /// Delivery happens only at the subsequent return-to-user boundary.
    //@ #[total]
    pub fn replace_mask(&mut self, mask: u32) -> u32
    //@ ensures prior { result ≡ self.old.blocked }
    //@ ensures updated { self.new ≡ specs.signal.masked self.old mask }
    {
        let old = self.blocked;
        self.blocked = mask;
        old
    }

    /// sigreturn is one-shot. Returning the restored a0 keeps the common
    /// ECALL epilogue from replacing it with a dummy syscall result.
    //@ #[total]
    pub fn restore(&mut self, cx: &mut TrapContext) -> u64
    //@ ensures saved { self.old.active < 32 → cx.new ≡ self.old.backup × self.new ≡ specs.signal.consumed self.old × result ≡ self.old.backup.a0 }
    //@ ensures absent { 32 ≤ self.old.active → self.new ≡ self.old × cx.new ≡ cx.old × result ≡ 0xffff_ffff_ffff_ffff }
    {
        if self.active >= 32 {
            return 0xffff_ffff_ffff_ffff;
        }
        self.active = 32;
        trap::copy_frame(&self.backup, cx);
        cx.a0
    }
}

/// Return the lowest eligible user signal or 32. Control signals are
/// processed in order only up to that position.
//@ #[total]
pub fn first(bits: u32) -> u64
//@ ensures rank { specs.signal.First bits result }
{
    let mut index = 0u64;
    while index < 32 {
        if index != 0 && index != 9 && index != 18 && index != 19 && bits & (1u32 << index) != 0 {
            return index;
        }
        index += 1;
    }
    32
}

/// The reference kernel checks these remaining pending bits even when
/// delivery is masked. Zero denotes a normal return, otherwise negate it.
//@ #[total]
pub fn fatal(bits: u32) -> u64
//@ ensures code { result ≡ specs.signal.fatal bits }
{
    if bits & 4 != 0 {
        2
    } else if bits & 16 != 0 {
        4
    } else if bits & 64 != 0 {
        6
    } else if bits & 256 != 0 {
        8
    } else if bits & 512 != 0 {
        9
    } else if bits & 2048 != 0 {
        11
    } else {
        0
    }
}

impl Signals {
    /// Both process and per-action masks filter kernel control signals.
    //@ #[total]
    fn ready(&self) -> u32
    //@ ensures exact { result ≡ specs.signal.ready self.now }
    {
        let extra = if self.active < 32 {
            self.action(self.active).1
        } else {
            0
        };
        self.pending & !(self.blocked | extra)
    }

    /// Handle SIGDEF, KILL, CONT and STOP before the selected user signal.
    //@ #[total]
    fn control(&mut self, bits: u32, limit: u64)
    //@ ensures exact { self.new ≡ specs.signal.control self.old bits limit }
    {
        if bits & 1 != 0 || (limit > 9 && bits & 512 != 0) {
            self.killed = true;
        }
        if limit > 18 && bits & 262144 != 0 {
            self.frozen = false;
            self.pending &= !262144;
        }
        if limit > 19 && bits & 524288 != 0 {
            self.frozen = true;
            self.pending &= !524288;
        }
    }

    /// The single backup is written only while idle. Restore invalidates
    /// it before the common syscall writeback and the next signal scan.
    //@ #[total]
    fn deliver(&mut self, cx: &mut TrapContext, sig: u64, handler: u64)
    //@ requires idle { 32 ≤ self.old.active × sig < 32 }
    //@ ensures saved { self.new ≡ specs.signal.saved self.old cx.old sig }
    //@ ensures user { cx.new ≡ specs.signal.entered cx.old sig handler }
    {
        self.pending &= !(1u32 << sig);
        self.active = sig;
        trap::copy_frame(cx, &mut self.backup);
        cx.sepc = handler;
        cx.a0 = sig;
    }

    /// Process control bits and at most one user action. The result
    /// names the first eligible user signal, even when its handler is zero.
    //@ #[total]
    pub fn scan(&mut self, cx: &mut TrapContext) -> u64
    //@ ensures deferred { self.old.active < 32 → result ≡ 32 }
    //@ ensures chosen { 32 ≤ self.old.active → specs.signal.First (specs.signal.ready self.old) result }
    //@ ensures state { self.new ≡ specs.signal.after self.old cx.old result }
    //@ ensures frame { cx.new ≡ specs.signal.next_frame self.old cx.old result }
    {
        let bits = self.ready();
        let sig = if self.active < 32 { 32 } else { first(bits) };
        self.control(bits, sig);
        if sig < 32 {
            let handler = self.action(sig).0;
            if handler != 0 {
                self.deliver(cx, sig, handler);
            }
        }
        sig
    }

    /// The caller yields and retries on true. Otherwise the second
    /// component is zero or the fatal signal number.
    //@ #[total]
    pub fn poll(&mut self, cx: &mut TrapContext) -> (bool, u64)
    //@ ensures fault { specs.signal.DefaultFault self.old → self.new ≡ self.old × cx.new ≡ cx.old }
    //@ ensures wait { (result.0 ≡ true) ↔ (self.new.frozen ≡ true × self.new.killed ≡ false) }
    //@ ensures code { result.1 ≡ cond result.0 0 (specs.signal.fatal self.new.pending) }
    //@ ensures busy { self.old.active < 32 → self.new.active ≡ self.old.active × self.new.backup ≡ self.old.backup × cx.new ≡ cx.old }
    //@ ensures idle { 32 ≤ self.new.active → cx.new ≡ cx.old }
    //@ ensures redirect {
    //@   32 ≤ self.old.active → self.new.active < 32 →
    //@   self.new.backup ≡ cx.old × specs.signal.First (specs.signal.ready self.old) self.new.active
    //@   × cx.new ≡ specs.signal.entered cx.old self.new.active (specs.signal.entry self.old.handlers self.new.active)
    //@   × cx.new.sepc ≢ 0
    //@ }
    {
        self.scan(cx);
        if self.frozen && !self.killed {
            (true, 0)
        } else {
            (false, fatal(self.pending))
        }
    }
}
