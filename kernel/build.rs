use std::env;

fn main() {
    let linker = env::var("KERNEL_LINKER_SCRIPT")
        .unwrap_or_else(|_| String::from("src/arch/aarch64/aarch64-qemu.ld"));

    println!("cargo::rerun-if-env-changed=KERNEL_LINKER_SCRIPT");
    println!("cargo::rerun-if-changed={linker}");
    println!("cargo:rustc-link-arg-bin=kernel=--script={linker}");
}
