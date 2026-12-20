//@ #![dialect(Rust)]

pub struct Pair {
    pub left: u32,
    pub right: u32,
    //@ ghost sorted: { left ≤ right },
}

//@ #[never_panics]
pub fn lower(pair: &Pair) -> u32
    //@ ghost limit: { ℕ }
    //@ requires bounded { pair.now.right ≤ limit }
    //@ ensures { result ≤ limit }
{
    pair.left
}
