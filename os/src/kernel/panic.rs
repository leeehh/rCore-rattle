//@ #![dialect(Rust)]
//! Panic diagnostics bypass the log threshold.

use crate::hal::Platform;

/// Each panic invocation has its own diagnostic context.
//@ #[total]
pub fn fail<P: Platform>(port: &mut P) -> crate::Exit
//@ requires fresh { P-Platform.phase port.old ≡ specs.cold }
//@ ensures sent { P-Platform.phase port.new ≡ specs.sent }
//@ ensures failure { P-Platform.status port.new ≡ 0x5352_5354 }
{
    port.report_panic();
    port.request_exit(0x5352_5354)
}
