//@ #![dialect(Rust)]
//! Socket keys, one-shot accept, TCP actions and datagram boundaries.
use crate::hal::net::Rows;

/// A vacant row is distinct even from a socket with an all-zero triple.
//@ #[total]
pub fn vacant() -> (u8, u32, u16, u16)
//@ ensures hole { result ≡ (0, 0, 0, 0) }
{
    (0, 0, 0, 0)
}

/// The reference kernel shares one three-field key space across UDP and TCP.
//@ #[total]
pub fn endpoint(ip: u32, local: u16, remote: u16) -> (u8, u32, u16, u16)
//@ ensures triple { result ≡ (1, ip, local, remote) }
{
    (1, ip, local, remote)
}

//@ #[total]
pub fn listener(port: u16, armed: bool) -> (u8, u32, u16, u16)
//@ ensures key { result ≡ (cond armed 3 2, 0, port, 0) }
{
    (if armed { 3 } else { 2 }, 0, port, 0)
}

/// Reaching the length means a miss for lookup, or append for allocation.
//@ #[total]
pub fn first<T: Rows>(rows: &T, key: (u8, u32, u16, u16)) -> u64
//@ ensures range { result ≤ T-Rows.count rows.now }
//@ ensures matched { result < T-Rows.count rows.now → T-Rows.cells rows.now result ≡ key }
//@ ensures lowest { (i : ℕ) → i < result → T-Rows.cells rows.now i ≢ key }
{
    let end = rows.length();
    let mut i = 0u64;
    while i < end {
        let r = rows.row(i);
        if r.0 == key.0 && r.1 == key.1 && r.2 == key.2 && r.3 == key.3 {
            return i;
        }
        i += 1;
    }
    end
}

//@ #[total]
pub fn claim(armed: &mut bool) -> bool
//@ ensures once { result ≡ armed.old × armed.new ≡ false }
{
    let accepted = *armed;
    *armed = false;
    accepted
}

pub const IGNORE: u8 = 0;
pub const ACCEPT: u8 = 1;
pub const FINISH: u8 = 2;
pub const DELIVER: u8 = 3;

/// FIN replies precede ordinary delivery, including a zero-length payload.
//@ #[total]
pub fn tcp(syn: bool, fin: bool, ack: bool, len: u64) -> u8
//@ ensures action { result ≡ specs.net.action syn fin ack len }
{
    if syn {
        ACCEPT
    } else if fin {
        FINISH
    } else if ack && len == 0 {
        IGNORE
    } else {
        DELIVER
    }
}

/// Copy one page fragment of a packet. After the last user fragment, discard
/// any unread suffix of this packet, even for a short TCP read.
//@ #[total]
pub fn fragment(length: u64, offset: u64, capacity: u64) -> u64
//@ requires inside { offset ≤ length }
//@ ensures cursor { offset ≤ result × result ≤ length }
//@ ensures exact { result ≡ specs.net.cut length offset capacity }
//@ ensures bound { result - offset ≤ capacity }
{
    if capacity < length - offset {
        offset + capacity
    } else {
        length
    }
}
