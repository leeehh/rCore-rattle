//@ #![dialect(Rust)]
//! Boot from linker-supplied bounds and a platform-selected log threshold.

use super::{bss, exit};
use crate::hal::Platform;

/// The last action requests shutdown. The RV64 entry waits if the device returns.
//@ #[total]
pub fn run<P: Platform>(port: &mut P, start: u64, end: u64, ceiling: u8)
//@ requires bounds { start ≤ end }
//@ requires position { P-Platform.next port.old ≡ start }
//@ requires region { P-Platform.limit port.old ≡ end }
//@ requires fresh { P-Platform.phase port.old ≡ specs.cold }
//@ requires config { P-Platform.pending port.old ≡ ceiling }
//@ requires levels { ceiling ≤ 5 }
//@ ensures sent { P-Platform.phase port.new ≡ specs.sent }
//@ ensures success { P-Platform.status port.new ≡ 0x5555 }
{
    bss::clear(port, start, end);
    port.init_log(ceiling);
    super::print_boot_info(port, ceiling);
    port.request_exit(exit::exit_word(exit::SUCCESS));
}
