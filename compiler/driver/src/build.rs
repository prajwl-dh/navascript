//! Native build pipeline: backend IR → object → linked executable.
//!
//! Tools are discovered from the toolchain prefix setting; the target triple
//! is queried from the toolchain and never hardcoded.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The aggressive optimization pipeline used by optimized builds and `--emit-ir`.
const OPTIMIZATION_PASSES: &str = "-passes=default<O3>";

/// Run the optimization pipeline over textual backend IR, returning optimized IR.
/// Shared by native builds and `--emit-ir` so both show the same final code.
pub fn optimize_backend_ir(ir: &str) -> Result<String, String> {
    let mut child = Command::new(toolchain_tool("opt"))
        .arg(OPTIMIZATION_PASSES)
        .arg("-S")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not run the optimizer: {error}"))?;
    child
        .stdin
        .take()
        .ok_or_else(|| "the optimizer has no stdin".to_owned())?
        .write_all(ir.as_bytes())
        .map_err(|error| format!("could not feed the optimizer: {error}"))?;
    let output = child
        .wait_with_output()
        .map_err(|error| format!("could not wait for the optimizer: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "the optimizer failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| format!("the optimizer emitted invalid backend IR: {error}"))
}

/// Locate the native toolchain installation.
pub fn toolchain_prefix() -> PathBuf {
    std::env::var_os("NAVASCRIPT_TOOLCHAIN_PREFIX")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/opt/homebrew/opt/llvm"))
}

fn toolchain_tool(name: &str) -> PathBuf {
    toolchain_prefix().join("bin").join(name)
}

/// Whether the external native toolchain is available. Tests use this to skip
/// native-only assertions on machines without the toolchain installed.
pub fn native_tools_available() -> bool {
    let present = |tool: &Path| {
        if tool.is_absolute() {
            tool.is_file()
        } else {
            which(tool).is_some()
        }
    };
    present(&toolchain_tool("llvm-config"))
        && present(&toolchain_tool("llc"))
        && present(&PathBuf::from("clang"))
}

/// The optimizer is only needed for optimized builds; unoptimized builds stay
/// usable without it. Optimized tests use this seam to skip cleanly when absent.
pub fn optimizer_available() -> bool {
    toolchain_tool("opt").is_file()
}

/// Native toolchain check for tests that request `--release`.
pub fn optimized_native_tools_available() -> bool {
    native_tools_available() && optimizer_available()
}

/// Ask the toolchain for the host target triple.
pub fn host_triple() -> Result<String, String> {
    let output = Command::new(toolchain_tool("llvm-config"))
        .arg("--host-target")
        .output()
        .map_err(|error| format!("could not run llvm-config: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "llvm-config --host-target failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Compile textual backend IR and the runtime sources into a native executable.
pub fn emit_native(
    ir: &str,
    runtime_files: &[(&str, &str, &str)],
    output: &Path,
    optimized: bool,
) -> Result<(), String> {
    if !native_tools_available() {
        return Err(format!(
            "native toolchain not found (toolchain prefix {}); install the native toolchain or set NAVASCRIPT_TOOLCHAIN_PREFIX",
            toolchain_prefix().display()
        ));
    }
    if optimized && !optimizer_available() {
        return Err(format!(
            "the optimizer was not found at {}; install it or use --no-opt",
            toolchain_tool("opt").display()
        ));
    }

    use std::sync::atomic::{AtomicU32, Ordering};
    static BUILD_ID: AtomicU32 = AtomicU32::new(0);
    let workdir = std::env::temp_dir().join(format!(
        "navascript-build-{}-{}",
        std::process::id(),
        BUILD_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&workdir);
    fs::create_dir_all(&workdir)
        .map_err(|error| format!("could not create build directory: {error}"))?;

    let result = build_in(&workdir, ir, runtime_files, output, optimized);
    let _ = fs::remove_dir_all(&workdir);
    result
}

fn build_in(
    workdir: &Path,
    ir: &str,
    runtime_files: &[(&str, &str, &str)],
    output: &Path,
    optimized: bool,
) -> Result<(), String> {
    let ir_path = workdir.join("program.ll");
    let object_path = workdir.join("program.o");
    fs::write(&ir_path, ir).map_err(|error| format!("could not write backend IR: {error}"))?;

    // The optimization pipeline runs only for optimized builds: the optimizer
    // applies the aggressive default pipeline, then the code generator lowers it.
    let backend_input = if optimized {
        let optimized_ir = optimize_backend_ir(ir)?;
        let path = workdir.join("program.opt.ll");
        fs::write(&path, optimized_ir)
            .map_err(|error| format!("could not write optimized backend IR: {error}"))?;
        path
    } else {
        ir_path.clone()
    };

    let mut runtime_objects = Vec::new();
    for (index, (name, _, source)) in runtime_files.iter().enumerate() {
        let path = workdir.join(name);
        fs::write(&path, source)
            .map_err(|error| format!("could not write runtime source {name}: {error}"))?;
        if name.ends_with(".h") {
            continue;
        }
        let object = workdir.join(format!("runtime_{index}.o"));
        run(
            Command::new("clang")
                .args(["-c", if optimized { "-O2" } else { "-O0" }])
                .arg("-I")
                .arg(workdir)
                .arg(&path)
                .arg("-o")
                .arg(&object),
            &format!("C compiler ({name})"),
        )?;
        runtime_objects.push(object);
    }

    let triple = host_triple()?;
    let opt = if optimized { "-O3" } else { "-O0" };
    run(
        Command::new(toolchain_tool("llc"))
            .args(["-filetype=obj", opt, "-mtriple", &triple])
            .arg("-o")
            .arg(&object_path)
            .arg(&backend_input),
        "code generator",
    )?;
    run(
        Command::new("clang")
            .arg("-o")
            .arg(output)
            .arg(&object_path)
            .args(&runtime_objects),
        "linker",
    )?;
    Ok(())
}

fn run(command: &mut Command, label: &str) -> Result<(), String> {
    let output = command
        .output()
        .map_err(|error| format!("could not run {label}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "{label} failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

fn which(program: &Path) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file())
}
