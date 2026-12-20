//@ #![dialect(Rust)]

//@ #[total]
pub fn larger(a: u32, b: u32) -> u32
    //@ ensures {
    //@     a ≤ result × b ≤ result
    //@ }
    //@ ensures member { result ≡ a ⊎ result ≡ b }
{
    if a < b {
        //@ prove! { a ≤ b };
        b
    } else {
        a
    }
}
