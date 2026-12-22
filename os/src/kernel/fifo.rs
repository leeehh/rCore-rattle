//@ #![dialect(Rust)]
use crate::hal::fifo::Inbox;
//@ #[total]
pub fn enqueue<Q: Inbox>(queue: &mut Q)
//@ requires room { Q-Inbox.space queue.old ≡ true }
//@ ensures size { Q-Inbox.count queue.new ≡ Q-Inbox.count queue.old + 1 }
//@ ensures last { Q-Inbox.ids queue.new (Q-Inbox.count queue.old) ≡ Q-Inbox.staged queue.old }
//@ ensures prefix { (i : ℕ) → i < Q-Inbox.count queue.old → Q-Inbox.ids queue.new i ≡ Q-Inbox.ids queue.old i }
{
    let tail = queue.length();
    queue.insert(tail);
}

/// Empty leaves both the queue and the staging area unchanged.
//@ #[total]
pub fn dequeue<Q: Inbox>(queue: &mut Q) -> bool
//@ ensures empty { (result ≡ false) ↔ (Q-Inbox.count queue.old ≡ 0) }
//@ ensures unchanged { result ≡ false → queue.new ≡ queue.old }
//@ ensures size { result ≡ true → Q-Inbox.count queue.new + 1 ≡ Q-Inbox.count queue.old }
//@ ensures head { result ≡ true → Q-Inbox.staged queue.new ≡ Q-Inbox.ids queue.old 0 }
//@ ensures suffix { result ≡ true → (i : ℕ) → i < Q-Inbox.count queue.new → Q-Inbox.ids queue.new i ≡ Q-Inbox.ids queue.old (i + 1) }
{
    if queue.length() == 0 {
        return false;
    }
    queue.take(0);
    true
}
