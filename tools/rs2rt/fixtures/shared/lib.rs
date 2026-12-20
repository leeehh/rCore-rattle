//@ #![dialect(Rust)]

pub mod ordered;
pub mod port;
mod select;

//@ #[total]
pub fn maximum(a: u32, b: u32) -> u32
    //@ ensures left { a ≤ result }
    //@ ensures right { b ≤ result }
    //@ ensures member { result ≡ a ⊎ result ≡ b }
{
    select::larger(a, b)
}
