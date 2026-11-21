use std::env;

fn main() {
    let linker = env::var("LOADER_LINKER_SCRIPT")
        .unwrap_or_else(|_| String::from("src/arch/aarch64/aarch64-qemu.ld"));
    let asm = env::var("LOADER_ASM").unwrap_or_else(|_| String::from("src/arch/aarch64/boot.s"));
    let target = env::var("CLANG_TARGET").unwrap_or_else(|_| String::from("aarch64-unknown-none"));

    println!("cargo::rerun-if-env-changed=LOADER_LINKER_SCRIPT");
    println!("cargo::rerun-if-env-changed=LOADER_ASM");
    println!("cargo::rerun-if-env-changed=CLANG_TARGET");
    println!("cargo::rerun-if-env-changed=KERNEL_PATH");
    println!("cargo::rerun-if-env-changed=INIT_TASK_PATH");
    println!("cargo::rerun-if-changed={linker}");
    println!("cargo::rerun-if-changed={asm}");
    println!("cargo::rerun-if-changed={}", env!("KERNEL_PATH"));
    println!("cargo::rerun-if-changed={}", env!("INIT_TASK_PATH"));
    println!("cargo:rustc-link-arg-bin=loader=--script={linker}");
    println!("cargo:rustc-link-arg=-z");
    println!("cargo:rustc-link-arg=nostart-stop-gc");
    println!("cargo:rustc-link-arg=-pie");

    cc::Build::new()
        .compiler("clang")
        .flag(format!("--target={target}"))
        .flag("-fPIC")
        .file(asm)
        .compile("boot");
}
