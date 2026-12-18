//! Shared test helpers for execution-tests.
//!
//! Provides utility functions for tool discovery, compilation, assembly, and
//! linking.  Pipeline orchestration (build_test_image, qemu_run, assert helpers)
//! has moved into `tyu test` — these tests call the driver binary instead.

use codegen_core::{AssemblerKind, Target};
use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------

pub fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn tyu_exe() -> PathBuf {
    workspace_root().join("target").join("debug").join("tyu")
}

// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn fixtures_manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("manifest.toml")
}

// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn runtime_dir(target: Target) -> PathBuf {
    let triple = std::str::from_utf8(target.triple()).unwrap();
    workspace_root().join("runtime").join(triple)
}

// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn sysroot_dir() -> PathBuf {
    workspace_root().join("sysroot")
}

/// The platform pack directory whose compiled descriptor (`platform.desc`)
/// sources MMIO aperture/device facts for a target's execution fixtures (P4).
// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn platform_desc_dir(target: Target) -> PathBuf {
    let triple = std::str::from_utf8(target.triple()).unwrap();
    if triple == "x86_64-unknown-linux-gnu" {
        workspace_root().join("runtime")
    } else {
        workspace_root().join("platforms").join(triple)
    }
}

/// The board identity (`platform_hash`, aperture table) a compiled descriptor
/// carries — decoded from `<target>/platform.desc` with the shared codec
/// (P6, decision D-5). Hosted loaders must carry this to accept modules
/// compiled against the same descriptor.
// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn board_identity_for(target: Target) -> (u64, Vec<lmod::board_table::BoardAperture>) {
    let desc_path = platform_desc_dir(target).join("platform.desc");
    let bytes = std::fs::read(&desc_path).expect("platform.desc present");
    let cd = codegen_core::compiled_desc::decode_compiled_desc(&bytes)
        .expect("compiled descriptor decodes");
    let apertures: Vec<lmod::board_table::BoardAperture> = cd
        .apertures()
        .iter()
        .map(|w| lmod::board_table::BoardAperture {
            name_hash: lmod::hash::fnv1a_u64(w.name.as_bytes()),
            base: w.base.unwrap_or(0) as u32,
            size: w.size,
            capability: codegen_core::compiled_desc::aperture_capability(&cd, w.id),
        })
        .collect();
    (cd.platform_hash, apertures)
}

// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn compiler_exe() -> PathBuf {
    workspace_root()
        .join("target")
        .join("debug")
        .join("tyu-compiler")
}

#[allow(dead_code)]
pub fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("tyu_exec_tests").join(format!(
        "{}_{}",
        label,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// ---------------------------------------------------------------------------
// Tool availability
// ---------------------------------------------------------------------------

/// Acceptable RISC-V toolchain binary names, in preference order. Re-exported
/// from `tyu`'s own canonical resolution lists so the test harness and the
/// product driver can never drift out of sync (previously hand-duplicated here).
// `mod common` is compiled into each test binary; not every binary references
// all three lists, so allow the per-binary unused-import warning.
#[allow(unused_imports)]
pub use tyu::toolchain::{
    RISCV_AS_CANDIDATES as RISCV_AS, RISCV_LD_CANDIDATES as RISCV_LD,
    RISCV_NM_CANDIDATES as RISCV_NM,
};

// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub struct DynamicTarget {
    pub target: Target,
    pub triple: &'static str,
    pub tools: &'static [&'static [&'static str]],
}

// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub const X86_DYNAMIC_TOOLS: &[&[&str]] = &[
    &["tyu-compiler"],
    &["fasm"],
    &["ld"],
    &["qemu-system-x86_64"],
];

// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub const ARM_DYNAMIC_TOOLS: &[&[&str]] = &[
    &["tyu-compiler"],
    &["arm-none-eabi-as"],
    &["arm-none-eabi-ld"],
    &["qemu-system-arm"],
];

// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub const RISCV_DYNAMIC_TOOLS: &[&[&str]] = &[
    &["tyu-compiler"],
    RISCV_AS,
    RISCV_LD,
    &["qemu-system-riscv32"],
];

// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub const DYNAMIC_TARGETS: &[DynamicTarget] = &[
    DynamicTarget {
        target: Target::X86_64UnknownNone,
        triple: "x86_64-unknown-none",
        tools: X86_DYNAMIC_TOOLS,
    },
    DynamicTarget {
        target: Target::ArmV7MUnknownNone,
        triple: "armv7m-unknown-none",
        tools: ARM_DYNAMIC_TOOLS,
    },
    DynamicTarget {
        target: Target::RiscV32UnknownNone,
        triple: "riscv32-unknown-none",
        tools: RISCV_DYNAMIC_TOOLS,
    },
];

/// Returns true if a named binary exists — either on `PATH`, in
/// `target/debug/`, or in `target/release/` (for workspace-built
/// binaries like `tyu-compiler`, `tyu`).
pub fn tool_available(name: &str) -> bool {
    if Command::new("sh")
        .args(["-c", "command -v -- \"$1\"", "probe", name])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return true;
    }
    let root = workspace_root();
    let p = root.join("target").join("debug").join(name);
    if p.exists() {
        return true;
    }
    root.join("target").join("release").join(name).exists()
}

/// Return the first available binary among a list of candidate names, or
/// `None` if none resolve.  Used for toolchains exposed under multiple names
/// (e.g. RISC-V newlib vs. linux-gnu).
pub fn first_available(candidates: &[&str]) -> Option<String> {
    candidates
        .iter()
        .find(|c| tool_available(c))
        .map(|c| c.to_string())
}

/// Environment-aware tool gating.
// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn require_tools(tools: &[&str]) -> bool {
    let groups: Vec<&[&str]> = tools.iter().map(std::slice::from_ref).collect();
    require_tool_groups(&groups)
}

/// Like [`require_tools`], but each entry is a list of acceptable candidate
/// names; a group is satisfied if ANY candidate resolves.  This lets a test
/// accept a toolchain regardless of which naming scheme it is installed under
/// (e.g. `riscv64-unknown-elf-as` OR `riscv64-linux-gnu-as`).
///
/// Under `CI`, a missing group panics (a silent skip in CI is a false green);
/// otherwise it prints `SKIP` and returns `false`.
pub fn require_tool_groups(groups: &[&[&str]]) -> bool {
    let missing: Vec<String> = groups
        .iter()
        .filter(|g| first_available(g).is_none())
        .map(|g| g.join("|"))
        .collect();
    if missing.is_empty() {
        return true;
    }
    if std::env::var("CI").is_ok() {
        panic!(
            "Required tools not available under CI: {}. \
             Install them or add them to PATH.",
            missing.join(", ")
        );
    }
    eprintln!(
        "SKIP: required tools not available ({})",
        missing.join(", ")
    );
    false
}

// ---------------------------------------------------------------------------
// Compilation helpers (used by runtime symbol checks)
// ---------------------------------------------------------------------------

/// Compile a .mod source file with tyu-compiler for the given target.
// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn compiler_compile(target: Target, src: &Path, out_dir: &Path, is_lib: bool) -> PathBuf {
    let triple = std::str::from_utf8(target.triple()).unwrap();
    let before: std::collections::HashSet<PathBuf> = std::fs::read_dir(out_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("o"))
        .collect();

    let mut args: Vec<String> = vec![
        "--emit=obj".into(),
        format!("--target={triple}"),
        format!("--sysroot={}", sysroot_dir().display()),
        format!("--out-dir={}", out_dir.display()),
        format!("-I={}", out_dir.display()),
        format!("--platform={}", platform_desc_dir(target).display()),
    ];
    if is_lib {
        args.push("--lib".into());
    }
    args.push(src.to_str().unwrap().into());

    let out = Command::new(compiler_exe())
        .args(&args)
        .output()
        .expect("tyu-compiler invocation failed");
    assert!(
        out.status.success(),
        "tyu-compiler failed to compile {}:\n{}",
        src.display(),
        String::from_utf8_lossy(&out.stderr)
    );

    std::fs::read_dir(out_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| p.extension().and_then(|x| x.to_str()) == Some("o") && !before.contains(p))
        .expect("tyu-compiler produced no .o file")
}

/// Assemble `runtime.asm`, the static entry hook, and any feature-specific optional runtime units
/// for the given target.  Returns a `Vec` of object paths.
///
/// Optional units (e.g. `static_entry.asm`, `modload.asm`) are assembled only when the
/// corresponding `.asm` file exists in the runtime directory.
// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn assemble_runtime(target: Target, out_dir: &Path) -> Vec<PathBuf> {
    let spec = target.spec();
    let rt_dir = runtime_dir(target);

    let mut objs = Vec::new();
    let stems = &["runtime", "static_entry", "concurrency", "modload"];
    for stem in stems {
        let asm = rt_dir.join(format!("{}.asm", stem));
        if !asm.exists() {
            continue;
        }
        let out = out_dir.join(format!("{}.o", stem));
        // GNU `as` resolves `.include "../include/..."` relative to its working
        // directory, not the source file.  Assemble from `rt_dir` (mirroring
        // `tyu`'s `build.rs`) so the shared `runtime/include/*.s` files resolve;
        // `out` is absolute so it is unaffected by the directory change.
        let asm_name = format!("{}.asm", stem);
        match spec.assembler {
            AssemblerKind::Fasm => {
                let status = Command::new("fasm")
                    .args([asm.to_str().unwrap(), out.to_str().unwrap()])
                    .status()
                    .expect("fasm invocation failed");
                assert!(status.success(), "fasm failed to assemble {stem}");
            }
            AssemblerKind::GasArm => {
                let status = Command::new("arm-none-eabi-as")
                    .current_dir(&rt_dir)
                    .args([
                        "-mcpu=cortex-m3",
                        "-mthumb",
                        &asm_name,
                        "-o",
                        out.to_str().unwrap(),
                    ])
                    .status()
                    .expect("arm-none-eabi-as invocation failed");
                assert!(
                    status.success(),
                    "arm-none-eabi-as failed to assemble {stem}"
                );
            }
            AssemblerKind::GasRiscV => {
                let as_bin = first_available(RISCV_AS)
                    .expect("no RISC-V assembler available (checked RISCV_AS)");
                let status = Command::new(&as_bin)
                    .current_dir(&rt_dir)
                    .args([
                        "-march=rv32im",
                        "-mabi=ilp32",
                        &asm_name,
                        "-o",
                        out.to_str().unwrap(),
                    ])
                    .status()
                    .unwrap_or_else(|_| panic!("{as_bin} invocation failed"));
                assert!(status.success(), "{as_bin} failed to assemble {stem}");
            }
            AssemblerKind::None => {
                // wasm32 target: the backend emits binary WebAssembly directly;
                // no assemble stage (PLAN-WASM-2 B1, D-W14). The .asm output is
                // NOT produced by the wasm backend; skip this stage.
                // The wasm file is written by the tyu-compiler driver directly.
            }
        }
        objs.push(out);
    }
    objs
}

/// Link object files + runtime into an ELF.
// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn link_image(target: Target, objs: &[PathBuf], out_dir: &Path) -> PathBuf {
    let spec = target.spec();
    let rt_dir = runtime_dir(target);
    let linker_script = rt_dir.join("link.ld");
    let out = out_dir.join("test.elf");
    let linker_name = core::str::from_utf8(spec.linker).expect("non-UTF-8 linker name");
    // Resolve toolchains exposed under multiple names (e.g. RISC-V newlib vs.
    // linux-gnu), matching `tyu`'s own linker resolution.
    let linker = match linker_name {
        "riscv32-elf-ld"
        | "riscv32-unknown-elf-ld"
        | "riscv64-unknown-elf-ld"
        | "riscv64-linux-gnu-ld" => {
            first_available(RISCV_LD).expect("no RISC-V linker available (checked RISCV_LD)")
        }
        other => other.to_string(),
    };
    let mut cmd = Command::new(&linker);
    // A multilib `riscv64-*-ld` defaults to elf64; force the rv32 emulation so
    // it accepts the elf32 objects (matching `tyu`'s `build.rs`).
    if matches!(spec.assembler, AssemblerKind::GasRiscV) {
        cmd.arg("-m").arg("elf32lriscv");
    }
    cmd.arg("-T").arg(&linker_script).arg("-o").arg(&out);
    for obj in objs {
        cmd.arg(obj);
    }
    let status = cmd
        .status()
        .unwrap_or_else(|_| panic!("{linker} invocation failed"));
    assert!(status.success(), "{linker} failed to link test image");
    out
}

/// Run an execution image through the product runner path.
// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn run_with_product_runner(
    target: Target,
    image: &Path,
    timeout: Duration,
) -> tyu::runner::RunOutcome {
    tyu::runner::Runner::for_target(target)
        .run(image, timeout)
        .expect("product runner execution failed")
}

/// Return the set of symbol names that MUST be present in a linked image
/// for a given feature set.  Core symbols are always required; optional
/// unit symbols are included iff the corresponding feature is enabled.
// Shared QEMU-harness helper surface; consumers span per-arch test binaries.
#[allow(dead_code)]
pub fn expected_symbols(feature_set: codegen_core::FeatureSet) -> Vec<&'static str> {
    let mut syms: Vec<&'static str> = vec![
        // Core runtime symbols (abi-contract §4.4.1).
        "__lang_start",
        "__lang_trap",
        "__lang_trap_loc",
        "__stack_overflow",
        "__lang_ds_base",
        "__lang_ds_limit",
        "__lang_ds_high",
    ];

    if feature_set.contains(codegen_core::Feature::Concurrency) {
        syms.extend_from_slice(&[
            "__task_spawn",
            "__task_yield",
            "__task_join",
            "__task_current",
            "__task_state",
            "__task_rsp",
            "__task_r15",
            "__task_r14",
            "__task_entry",
            "__task_ds_mem",
            "__task_cs_mem",
            "__task_g_head",
            "__task_g_tail",
            "__task_g_buf",
            "__chan_next",
            "__chan_inuse",
            "__chan_head",
            "__chan_tail",
            "__chan_buf",
        ]);
    }

    if feature_set.contains(codegen_core::Feature::ModuleLoading) {
        syms.extend_from_slice(&["__lang_modpack_start", "__lang_modpack_end"]);
    }

    syms
}
