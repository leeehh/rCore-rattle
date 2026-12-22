//@ #![dialect(Rust)]
/// One exclusively borrowed device queue with a staged item.
/// An item identifies one event, byte or packet including its payload.
pub trait Inbox {
    //@ ghost count: { Self → ℕ };
    //@ ghost ids: { Self → ℕ → ℕ };
    //@ ghost staged: { Self → ℕ };
    //@ ghost space: { Self → Bool };

    fn length(&self) -> u64
    //@ ensures size { result ≡ count self.now }
    ;

    fn insert(&mut self, index: u64)
    //@ requires room { space self.old ≡ true }
    //@ requires position { index ≤ count self.old }
    //@ ensures size { count self.new ≡ count self.old + 1 }
    //@ ensures item { ids self.new index ≡ staged self.old }
    //@ ensures prefix { (i : ℕ) → i < index → ids self.new i ≡ ids self.old i }
    //@ ensures suffix { (i : ℕ) → index ≤ i → i < count self.old → ids self.new (i + 1) ≡ ids self.old i }
    ;

    fn take(&mut self, index: u64)
    //@ requires valid { index < count self.old }
    //@ ensures size { count self.new + 1 ≡ count self.old }
    //@ ensures packet { staged self.new ≡ ids self.old index }
    //@ ensures prefix { (i : ℕ) → i < index → ids self.new i ≡ ids self.old i }
    //@ ensures suffix { (i : ℕ) → index ≤ i → i < count self.new → ids self.new i ≡ ids self.old (i + 1) }
    ;
}
