pub struct Board {
    pub target: &'static str,
    pub loader_rustflags: &'static str,
    pub clang_target: &'static str,
    pub loader_asm: &'static str,
    pub loader_linker_script: &'static str,
    pub kernel_linker_script: &'static str,
    pub qemu: &'static str,
    pub qemu_args: &'static [&'static str],
}

static QEMU: Board = Board {
    target: "aarch64-unknown-none-softfloat",
    loader_rustflags: "-C relocation-model=pie -C code-model=small -C debug-assertions",
    clang_target: "aarch64-unknown-none",
    loader_asm: "src/arch/aarch64/boot.s",
    loader_linker_script: "src/arch/aarch64/aarch64-qemu.ld",
    kernel_linker_script: "src/arch/aarch64/aarch64-qemu.ld",
    qemu: "qemu-system-aarch64",
    qemu_args: &[
        "-machine",
        "virt,gic-version=3",
        "-m",
        "2G",
        "-cpu",
        "cortex-a53",
        "-nographic",
    ],
};

pub fn find(name: &str) -> Result<&'static Board, String> {
    match name {
        "qemu" => Ok(&QEMU),
        _ => Err(format!("Unknown board {name:?}. Supported boards: qemu")),
    }
}
