static TARGET_PATH: &str = "../user-ch9/target/riscv64gc-unknown-none-elf/release/";

fn main() {
    println!("cargo:rerun-if-changed=../user-ch9/src/");
    println!("cargo:rerun-if-changed={}", TARGET_PATH);
}
