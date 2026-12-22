//@ #![dialect(Rust)]
//! Stable view of the ordered run queue while the scheduler owns its borrow.

pub trait Ready {
    //@ ghost count: { Self → ℕ };
    //@ ghost ids: { Self → ℕ → ℕ };
    //@ ghost removed: { Self → ℕ };
    //@ ghost selected: { Self → ℕ };
    //@ ghost charged: { Self → ℕ };
    //@ ghost priorities: { Self → ℕ → ℕ };
    //@ ghost scores: { Self → ℕ → ℕ };

    fn len(&self) -> u64
//@ ensures size { result ≡ count self.now }
    ;

    fn stride(&self, index: u64) -> u64
//@ requires rank { index < count self.now }
    //@ ensures score { result ≡ scores self.now index }
    ;

    fn priority(&self, index: u64) -> u64
//@ requires rank { index < count self.now }
    //@ ensures value { result ≡ priorities self.now index }
    ;

    /// Move the indexed TCB into the result slot and assign its new stride.
    /// The selected rank is ghost state observed at the removal boundary.
    fn take(&mut self, index: u64, updated: u64)
    //@ requires rank { index < count self.old }
    //@ ensures size { count self.new + 1 ≡ count self.old }
    //@ ensures rank_changed { removed self.new ≡ index }
    //@ ensures identity { selected self.new ≡ ids self.old index }
    //@ ensures stride { charged self.new ≡ updated }
    //@ ensures order { specs.switch.Removed index (count self.new) (ids self.old) (ids self.new) }
    //@ ensures others { specs.switch.Removed index (count self.new) (scores self.old) (scores self.new) }
    //@ ensures keep_priorities { specs.switch.Removed index (count self.new) (priorities self.old) (priorities self.new) }
    ;
}
