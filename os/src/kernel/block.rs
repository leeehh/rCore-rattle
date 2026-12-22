//@ #![dialect(Rust)]
//! The scheduler handoff and the IRQ delivery path share token identity.

use crate::hal::block::{Request, Used};

//@ #[total]
pub fn transfer<R: Request>(request: &mut R, asynchronous: bool) -> bool
//@ requires locked { (R-Request.sample request.old).phase ≡ 0 }
//@ ensures status { result ≡ (R-Request.sample request.old).status }
//@ ensures finished { (R-Request.sample request.new).phase ≡ cond asynchronous 4 5 }
//@ ensures same { (R-Request.sample request.new).token ≡ (R-Request.sample request.old).token }
//@ ensures read { result ≡ true → (R-Request.sample request.old).writing ≡ false → (R-Request.sample request.new).host ≡ (R-Request.sample request.old).disk }
//@ ensures write { result ≡ true → (R-Request.sample request.old).writing ≡ true → (R-Request.sample request.new).disk ≡ (R-Request.sample request.old).host }
{
    if !asynchronous {
        return request.synchronous();
    }
    let token = request.submit();
    request.block_on(token);
    request.unlock();
    request.switch();
    request.successful()
}

/// One iteration of the interrupt drain. A missing used entry does not wake.
//@ #[total]
pub fn service<U: Used>(queue: &mut U) -> bool
//@ requires idle { U-Used.notifying queue.old ≡ false }
//@ ensures more { result ≡ U-Used.available queue.old }
//@ ensures done { U-Used.notifying queue.new ≡ false }
//@ ensures exact { result ≡ true → U-Used.signalled queue.new ≡ U-Used.head queue.old }
//@ ensures empty { result ≡ false → U-Used.signalled queue.new ≡ U-Used.signalled queue.old }
{
    let entry = queue.pop();
    if entry.0 {
        queue.signal(entry.1);
    }
    entry.0
}

/// Five independent three-descriptor chains fit in the 16-entry queue.
/// Headers reside after the avail ring in the first of two pinned pages.
//@ #[total]
pub fn chain(slot: u16) -> (u16, u16)
//@ requires range { slot < 5 }
//@ ensures token { result.0 ≡ slot * 3 × result.0 + 2 < 16 }
//@ ensures header { result.1 ≡ 512 + slot * 16 × 512 ≤ result.1 × result.1 + 16 ≤ 4096 }
{
    (slot * 3, 512 + slot * 16)
}

//@ #[total]
pub fn slot(token: u32) -> (bool, u32)
//@ ensures valid { (result.0 ≡ true) ↔ (token < 15 × token % 3 ≡ 0) }
//@ ensures inverse { result.0 ≡ true → result.1 < 5 × token ≡ 3 * result.1 }
{
    (token < 15 && token % 3 == 0, token / 3)
}

//@ #[total]
pub fn advance(cursor: u16) -> (u16, u16)
//@ ensures index { result.0 ≡ cursor % 16 × result.0 < 16 }
//@ ensures next { result.1 ≡ (cursor + 1) % 65536 }
{
    (cursor % 16, if cursor == 65535 { 0 } else { cursor + 1 })
}

//@ #[total]
pub fn descriptor(token: u16, i: u16, header: u64, buf: u64, status: u64, out: bool) -> (u64, u32, u16, u16)
//@ requires chain { token ≤ 12 × i < 3 }
//@ ensures header { i ≡ 0 → result ≡ (header, 16, 1, token + 1) }
//@ ensures payload { i ≡ 1 → result ≡ (buf, 512, cond out 1 3, token + 2) }
//@ ensures status { i ≡ 2 → result ≡ (status, 1, 2, 0) }
{
    if i == 0 {
        (header, 16, 1, token + 1)
    } else if i == 1 {
        (buf, 512, if out { 1 } else { 3 }, token + 2)
    } else {
        (status, 1, 2, 0)
    }
}
