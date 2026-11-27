use crate::{board, config::*, utils};
use postcard::to_io;
use serde::Deserialize;
use std::env;
use std::fs::{create_dir_all, read_dir, File, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, BufRead, BufReader, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::NamedTempFile;

struct Build<'a> {
    config: &'a BuildScript,
    board: &'static board::Board,
    output: PathBuf,
    _lock: File,
}

impl<'a> Build<'a> {
    fn new(config: &'a BuildScript, mode: &str) -> Result<Self, String> {
        let board = board::find(&config.board)?;
        let mut hash = DefaultHasher::new();

        config.path.hash(&mut hash);

        let name = config.path.file_stem().unwrap().to_string_lossy();
        let output = Path::new(env!("CARGO_TARGET_DIR"))
            .join("xtask")
            .join(format!("{name}-{:016x}", hash.finish()))
            .join(&config.board)
            .join(mode);

        create_dir_all(&output)
            .map_err(|err| format!("Could not create {}: {err}", output.display()))?;

        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(output.join(".lock"))
            .map_err(|err| format!("Could not open build lock in {}: {err}", output.display()))?;

        info!("Acquiring build lock for {}", output.display());
        lock.lock()
            .map_err(|err| format!("Could not lock {}: {err}", output.display()))?;

        Ok(Self {
            config,
            board,
            output,
            _lock: lock,
        })
    }

    fn binary(&self, name: &str) -> PathBuf {
        self.output
            .join("cargo")
            .join(self.board.target)
            .join("debug")
            .join(name)
    }

    fn cargo(&self, command: &str, manifest: &Path) -> Command {
        let mut cargo = cargo(command, manifest);

        cargo
            .arg("--target-dir")
            .arg(self.output.join("cargo"))
            .args(["--target", self.board.target])
            .env("BOARD_TYPE", &self.config.board)
            .env("CPIO_PATH", self.output.join("archive.cpio"))
            .env("KERNEL_LINKER_SCRIPT", self.board.kernel_linker_script);

        cargo
    }
}

fn visit_dirs<F: FnMut(&Path) -> Result<(), String>>(dir: &Path, f: &mut F) -> Result<(), String> {
    let entries = read_dir(dir)
        .map_err(|err| format!("Could not read directory {}: {err}", dir.display()))?;

    for entry in entries {
        let entry =
            entry.map_err(|err| format!("Could not read directory {}: {err}", dir.display()))?;

        if matches!(entry.file_name().to_str(), Some(".git" | "target")) {
            continue;
        }

        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|err| format!("Could not inspect {}: {err}", path.display()))?;

        if kind.is_dir() {
            f(&path)?;
            visit_dirs(&path, f)?;
        } else if kind.is_symlink() && path.is_dir() {
            f(&path)?;
        }
    }

    Ok(())
}

fn cargo(command: &str, manifest: &Path) -> Command {
    let mut cargo = Command::new("cargo");

    cargo.arg(command).arg("--manifest-path").arg(manifest);

    cargo
}

fn build_component_with_manifest(comp: &Component, build: &Build) -> Result<(), String> {
    build_component(&comp.name, &comp.manifest, build, "build")?;

    let tmpfile = NamedTempFile::new().map_err(|err| {
        format!(
            "Could not create a temporary manifest for {}: {err}",
            comp.name
        )
    })?;
    let mut section = std::ffi::OsString::from(".manifest=");
    let mut objcopy = Command::new("llvm-objcopy");

    to_io(comp, tmpfile.as_file())
        .map_err(|err| format!("Could not serialize manifest for {}: {err}", comp.name))?;
    section.push(tmpfile.path());
    objcopy
        .arg("--add-section")
        .arg(section)
        .args(["--set-section-flags", ".manifest=noload,readonly"])
        .arg(build.binary(&comp.name));

    utils::run(&mut objcopy)
}

fn absolutize_rust_error(line: &str, cwd: &Path) -> Option<String> {
    const MARKER: &str = "--> ";

    let marker_end = line.find(MARKER)? + MARKER.len();
    let mut path_start = marker_end;

    // Rustc can reset the marker's color before printing the filename.
    while line[path_start..].starts_with("\x1b[") {
        path_start += line[path_start..].find('m')? + 1;
    }

    let location = line[path_start..].trim_end();
    let (path_and_line, column) = location.rsplit_once(':')?;
    let (path, row) = path_and_line.rsplit_once(':')?;

    row.parse::<usize>().ok()?;
    column.parse::<usize>().ok()?;

    if Path::new(path).is_absolute() {
        return None;
    }

    Some(format!(
        "{}{}{}",
        &line[..path_start],
        cwd.join(path).display(),
        &line[path_start + path.len()..]
    ))
}

fn stream_diagnostics<R: io::Read>(stderr: R, cwd: &Path) -> io::Result<()> {
    let mut reader = BufReader::new(stderr);
    let mut output = io::stderr().lock();
    let mut line = Vec::new();

    while reader.read_until(b'\n', &mut line)? != 0 {
        if let Some(absolute) = std::str::from_utf8(&line)
            .ok()
            .and_then(|line| absolutize_rust_error(line, cwd))
        {
            output.write_all(absolute.as_bytes())?;
        } else {
            output.write_all(&line)?;
        }

        line.clear();
    }

    Ok(())
}

fn build_component(
    name: &str,
    manifest: &Path,
    build: &Build,
    command: &str,
) -> Result<(), String> {
    info!("Running cargo {command} for {name}");

    let opt_level = if let Some(ref lvl) = build.config.opt_level {
        format!(" -C opt-level={lvl}")
    } else {
        String::new()
    };
    let mut cargo = build.cargo(command, manifest);

    cargo
        .args(["--bin", name])
        .env(
            "RUSTFLAGS",
            format!("-C force-frame-pointers -C debug-assertions{opt_level}"),
        )
        .stderr(Stdio::piped());

    if io::stderr().is_terminal() && env::var_os("CARGO_TERM_COLOR").is_none() {
        cargo.arg("--color=always");
    }

    let mut child = utils::spawn(&mut cargo)?;
    let diagnostics = stream_diagnostics(
        child.stderr.take().expect("Cargo stderr is piped"),
        manifest.parent().expect("manifest has a parent directory"),
    );

    utils::wait(&cargo, &mut child)?;
    diagnostics.map_err(|err| format!("Could not stream Cargo diagnostics for {name}: {err}"))
}

fn build_test_kernel(build: &Build) -> Result<PathBuf, String> {
    #[derive(Deserialize)]
    struct Artifact {
        reason: String,
        manifest_path: PathBuf,
        executable: Option<PathBuf>,
    }

    info!("Building kernel tests");

    let manifest = Path::new(env!("CARGO_WORKSPACE_DIR")).join("kernel/Cargo.toml");
    let mut cargo = build.cargo("test", &manifest);

    cargo
        .args([
            "--no-run",
            "--bin",
            "kernel",
            "--message-format=json-render-diagnostics",
        ])
        .env("RUSTFLAGS", "-C force-frame-pointers")
        .stderr(Stdio::inherit());

    let output = cargo
        .output()
        .map_err(|err| format!("Could not run {}: {err}", utils::command_line(&cargo)))?;

    utils::check_status(&cargo, output.status)?;

    for line in output.stdout.split(|&byte| byte == b'\n') {
        if let Ok(artifact) = serde_json::from_slice::<Artifact>(line)
            && artifact.reason == "compiler-artifact"
            && artifact.manifest_path == manifest
            && let Some(path) = artifact.executable
        {
            return Ok(path);
        }
    }

    Err(format!(
        "Cargo did not report a test executable for {}",
        manifest.display()
    ))
}

fn build_loader(kernel: &Path, build: &Build) -> Result<(), String> {
    info!("Building loader");

    let manifest = Path::new(env!("CARGO_WORKSPACE_DIR")).join("loader/Cargo.toml");
    let mut cargo = build.cargo("build", &manifest);
    let mut objcopy = Command::new("llvm-objcopy");

    // The loader's linker variable access depends on this code model.
    cargo
        .args(["-Z", "build-std=core"])
        .env("RUSTFLAGS", build.board.loader_rustflags)
        .env("CLANG_TARGET", build.board.clang_target)
        .env("LOADER_ASM", build.board.loader_asm)
        .env("LOADER_LINKER_SCRIPT", build.board.loader_linker_script)
        .env("KERNEL_PATH", kernel)
        .env("INIT_TASK_PATH", build.binary("roottask"));
    utils::run(&mut cargo)?;

    objcopy
        .args(["-O", "binary"])
        .arg(build.binary("loader"))
        .arg(build.output.join("loader.bin"));
    utils::run(&mut objcopy)?;

    info!(
        "Boot image written to {}",
        build.output.join("loader.bin").display()
    );
    Ok(())
}

fn prepare_cpio(build: &Build) -> Result<(), String> {
    let components = &build.config.component;
    let destination = build.output.join("archive.cpio");

    info!(
        "Packaging {} components into {}",
        components.len(),
        destination.display()
    );

    let dir = destination
        .parent()
        .expect("archive has a parent directory");
    let archive = NamedTempFile::new_in(dir).map_err(|err| {
        format!(
            "Could not create a temporary archive in {}: {err}",
            dir.display()
        )
    })?;
    let output = archive
        .reopen()
        .map_err(|err| format!("Could not open {}: {err}", archive.path().display()))?;
    let mut files = String::new();
    let mut cpio = Command::new("cpio");

    for comp in components {
        files.push_str(format!("{}\n", build.binary(&comp.name).display()).as_str());
    }

    cpio.arg("-oc").stdin(Stdio::piped()).stdout(output);

    let mut child = utils::spawn(&mut cpio)?;
    let mut stdin = child.stdin.take().expect("cpio stdin is piped");
    let write_result = stdin.write_all(files.as_bytes());

    drop(stdin);
    utils::wait(&cpio, &mut child)?;
    write_result.map_err(|err| format!("Could not send the file list to cpio: {err}"))?;
    archive
        .persist(&destination)
        .map_err(|err| format!("Could not save {}: {err}", destination.display()))?;

    Ok(())
}

fn build_userspace(build: &Build, command: &str) -> Result<(), String> {
    for comp in &build.config.component {
        if command == "clippy" {
            build_component(&comp.name, &comp.manifest, build, command)?;
        }

        build_component_with_manifest(comp, build)?;
    }

    prepare_cpio(build)?;
    build_component(
        "roottask",
        &Path::new(env!("CARGO_WORKSPACE_DIR")).join("userspace/services/roottask/Cargo.toml"),
        build,
        command,
    )
}

pub fn build(config: &BuildScript) -> Result<(), String> {
    let build = Build::new(config, "build")?;

    build_impl(&build)
}

fn build_impl(build: &Build) -> Result<(), String> {
    let config = build.config;

    info!("Building {}", config.name);

    build_userspace(build, "build")?;
    build_component(
        "kernel",
        &Path::new(env!("CARGO_WORKSPACE_DIR")).join("kernel/Cargo.toml"),
        build,
        "build",
    )?;
    build_loader(&build.binary("kernel"), build)
}

pub fn clippy(config: &BuildScript) -> Result<(), String> {
    let build = Build::new(config, "build")?;

    info!("Checking {}", config.name);

    build_userspace(&build, "clippy")?;
    build_component(
        "kernel",
        &Path::new(env!("CARGO_WORKSPACE_DIR")).join("kernel/Cargo.toml"),
        &build,
        "clippy",
    )
}

pub fn test(config: &BuildScript) -> Result<(), String> {
    let build = Build::new(config, "test")?;
    let kernel = build_test_kernel(&build)?;

    // build_userspace(&build, "build")?;
    build_loader(&kernel, &build)?;

    run_qemu(
        &build,
        None,
        &["-semihosting-config", "enable=on,target=native"],
    )
}

fn run_qemu(build: &Build, extra: Option<&str>, options: &[&str]) -> Result<(), String> {
    let executable = if let Some(qemu) = env::var_os("QEMU") {
        qemu
    } else {
        build.board.qemu.into()
    };
    let mut qemu = Command::new(executable);

    qemu.args(build.board.qemu_args)
        .arg("-kernel")
        .arg(build.output.join("loader.bin"));

    if let Some(extra) = extra {
        qemu.args(extra.split_whitespace());
    }

    qemu.args(options);
    info!("Starting QEMU: {}", utils::command_line(&qemu));

    utils::run(&mut qemu)
}

pub fn run(config: &BuildScript, gdb: bool) -> Result<(), String> {
    let build = Build::new(config, "build")?;
    let mut options = Vec::new();

    build_impl(&build)?;

    if gdb {
        info!("QEMU will wait for GDB on port 1234 before booting");
        options.extend(["-s", "-S"]);
    }

    run_qemu(&build, config.extra_qemu_args.as_deref(), &options)
}

pub fn fmt() -> Result<(), String> {
    visit_dirs(Path::new(env!("CARGO_WORKSPACE_DIR")), &mut |dir| {
        let manifest = dir.join("Cargo.toml");

        if manifest.is_file() {
            let mut cargo = cargo("fmt", &manifest);

            info!("Formatting {}", manifest.display());
            utils::run(&mut cargo)?;
        }

        Ok(())
    })
}
