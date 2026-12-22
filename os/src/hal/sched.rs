//@ #![dialect(Rust)]
//! An exclusively borrowed run queue and the thread removed by a dispatch.
pub trait Ready {
    //@ ghost count: { Self → ℕ };
    //@ ghost ids: { Self → ℕ → ℕ };
    //@ ghost selected: { Self → ℕ };

    fn len(&self) -> u64
    //@ ensures size { result ≡ count self.now }
    ;

    fn take(&mut self, index: u64)
    //@ requires rank { index < count self.old }
    //@ ensures size { count self.new + 1 ≡ count self.old }
    //@ ensures identity { selected self.new ≡ ids self.old index }
    //@ ensures order { specs.switch.Removed index (count self.new) (ids self.old) (ids self.new) }
    ;
}
