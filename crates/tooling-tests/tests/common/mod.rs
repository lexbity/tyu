//! Shared test helpers for S2 phase integration tests.
//!
//! Consolidates duplicated helper functions across phase test files.

// This module is included by multiple test binaries; each uses only a subset
// of the helpers, so unused-item warnings here are false positives.
#![allow(dead_code)]

pub mod bin;

use hosted::loader::HostedLoaderPlatform;
use hosted::mem;
use lmod::validate::Container;
use loader_core::apertures::ApertureRegistry;
use loader_core::load::load_module;
use loader_core::platform::TrustLevel;
use loader_core::symbols::SymMap;
use std::path::PathBuf;
use std::process::Command;

use std::fs;
use std::path::Path;

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// PLAN-VERIFY-3 fixture corpus (shared by the statement-golden and
// stackmeta exporter suites; the verify-corpus gate's own corpus plus the
// rich inline fixtures).
// ---------------------------------------------------------------------------

/// The positive file corpus: every module `--emit=obligations` builds and
/// declares a DISTINCT module (the golden store is keyed by
/// `<Module>.json`).
pub const POSITIVE_FIXTURES: &[&str] = &[
    "ci/verify-corpus/clean.mod",
    "ci/verify-corpus/contract.mod",
    "ci/verify-corpus/event-loop.mod",
    "ci/verify-corpus/open-cast.mod",
];

/// Rich inline fixtures: obligation shapes the file corpus lacks or
/// under-covers — typed subtype casts/returns (`Bank` shape), contracts
/// with an authored `intent "…"` clause (§Q17), and a word with several
/// cast sites.
pub const RICH_FIXTURES: &[(&str, &str)] = &[
    (
        "Bank",
        "\
module Bank;
subtype Percent = i64 range 0..100;
subtype Counter = i64 range 0..1000000;
: clamp ( i64 -- Percent )
  dup 100 > [ drop 100 ] [ ] if
  dup 0 < [ drop 0 ] [ ] if
  as Percent ;
: bounded_inc ( Percent -- Percent ) 1 + as Percent ;
: main ( -- Counter ) 50 as Percent bounded_inc as Counter ;
end;
",
    ),
    (
        "Lending",
        "\
module Lending;
subtype Percent = i64 range 0..100;
export { withdraw } ;
: pct-in-range ( Percent -- Percent bool )
  dup 0 >= [ dup 100 <= ] [ 0 0 == ] if ;
: withdraw ( Percent -- bool )
  needs [ pct-in-range ] intent \"withdraw never exceeds balance\"
  drop true ;
end;
",
    ),
];

/// The registered triples the statement pipeline is parameterized over (§Q3) —
/// statement hashes MUST differ across triples and be pinned per triple.
pub const TRIPLES: &[&str] = &[
    "x86_64-unknown-linux-gnu",
    "x86_64-unknown-none",
    "armv7m-unknown-none",
    "riscv32-unknown-none",
    "wasm32-unknown-unknown",
];

pub fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

pub fn exe(name: &str) -> PathBuf {
    workspace_root().join("target").join("debug").join(name)
}

/// Product binaries some helpers spawn (`tyu-compiler`, `lmod-pack`, …), built once
/// on first use. `cargo test --workspace` does not guarantee another suite
/// built them first, so spawning without this gate makes pass/fail depend on
/// suite execution order (the `lmod-pack` NotFound race).
static BINS_ONCE: std::sync::Once = std::sync::Once::new();
pub fn ensure_bins() {
    BINS_ONCE.call_once(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
        let status = Command::new(cargo)
            .current_dir(workspace_root())
            .args([
                "build",
                "-q",
                "-p",
                "tyu-compiler",
                "-p",
                "lmod-pack",
                "-p",
                "lmod-sign",
                "-p",
                "lmod-encrypt",
            ])
            .status()
            .expect("cargo build for helper binaries");
        assert!(status.success(), "building helper binaries failed");
    });
}

/// The `--platform=<dir>` argument pointing at the hosted runtime descriptor
/// (P4). Tooling-test register maps bind `board.<instance>` against it.
pub fn platform_arg() -> String {
    format!(
        "--platform={}",
        workspace_root()
            .join("runtime/linux-x86_64-hosted")
            .display()
    )
}

pub fn fresh_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("tyu_lang_tests").join(format!(
        "{}_{}",
        label,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// ---------------------------------------------------------------------------
// Compilation
// ---------------------------------------------------------------------------

/// Compile a .mod with --emit=asm (static build) and return the exit code.
pub fn static_exit_code(source: &str, dir: &PathBuf) -> i32 {
    std::fs::write(dir.join("S.mod"), source).unwrap();
    let out = Command::new(exe("tyu-compiler"))
        .current_dir(dir)
        .args(["--emit=asm", "S.mod"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "tyu-compiler --emit=asm failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    std::fs::write(dir.join("S.asm"), &out.stdout).unwrap();
    let status = Command::new("fasm")
        .current_dir(dir)
        .args(["S.asm", "S_bin"])
        .status()
        .unwrap();
    assert!(status.success(), "fasm failed");
    set_exec(&dir.join("S_bin"));
    Command::new(dir.join("S_bin"))
        .status()
        .unwrap()
        .code()
        .unwrap_or(-1)
}

/// Compile a .mod to .o and pack to .lmod.  Returns the .lmod path.
pub fn compile_and_pack(source: &str, out_dir: &PathBuf) -> PathBuf {
    ensure_bins();
    std::fs::write(out_dir.join("M.mod"), source).unwrap();
    let status = Command::new(exe("tyu-compiler"))
        .current_dir(out_dir)
        .args([
            "--emit=obj",
            "--target=x86_64-unknown-linux-gnu",
            "--out-dir=.",
            "M.mod",
        ])
        .status()
        .unwrap();
    assert!(status.success(), "tyu-compiler --emit=obj failed");
    let o_path = out_dir.join("Main.o");
    assert!(o_path.exists(), "Main.o not produced");
    let lmod_path = out_dir.join("Main.lmod");
    let status = Command::new(exe("lmod-pack"))
        .current_dir(out_dir)
        .args(["Main.o", "Main.lmod"])
        .status()
        .unwrap();
    assert!(status.success(), "lmod-pack failed");
    lmod_path
}

// ---------------------------------------------------------------------------
// Dynamic loading helpers
// ---------------------------------------------------------------------------

pub extern "C" fn extern_c_fn_stub() {}

/// Allocate a separate writable page for runtime data variables
/// (__lang_ds_high).  These must stay writable even after code pages
/// are flipped to RX.
pub fn allocate_runtime_page() -> usize {
    let page = mem::mmap_anon(4096, mem::prot::READ | mem::prot::WRITE).unwrap() as *mut u8;
    page as usize
}

/// Register the test runtime symbols through the generated `.lang.symtab`
/// byte-table API used by device boot.
///
/// Returns the address that was registered for `__stack_overflow`. Callers
/// that assert on the ABS32/absolute relocations must use THIS returned
/// value — re-deriving `extern_c_fn_stub as *const ()` at a second site is
/// not stable: the compiler may emit a cloned copy of the (empty) stub and
/// bind the two references to different clones, which makes the relocation
/// look "off by a constant" when it is in fact correct (it wrote exactly
/// the registered symtab value).
pub fn register_test_runtime_symtab(map: &mut SymMap<'_, 256>, ds_high_addr: usize) -> usize {
    let stub = extern_c_fn_stub as *const () as usize;
    let entries = [
        (lmod::hash::fnv1a_u64(b"__stack_overflow"), stub),
        (lmod::hash::fnv1a_u64(b"__lang_ds_high"), ds_high_addr),
        (lmod::hash::fnv1a_u64(b"__lang_trap"), stub),
        (lmod::hash::fnv1a_u64(b"__lang_trap_loc"), stub),
    ];

    let mut bytes = Vec::with_capacity(8 + entries.len() * 16);
    bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    for (hash, addr) in entries {
        bytes.extend_from_slice(&hash.to_le_bytes());
        bytes.extend_from_slice(&(addr as u64).to_le_bytes());
    }
    map.register_symtab_bytes(&bytes).unwrap();
    stub
}

/// Load a .lmod, call `main`, and return the result.
pub fn dynamic_load_value(source: &str, dir: &PathBuf) -> i64 {
    let lmod_path = compile_and_pack(source, dir);
    let raw = std::fs::read(&lmod_path).unwrap();
    let container = Container::parse(&raw).unwrap();
    let h = LoaderHarness::new(container.header().abi_hash);
    h.load_and_run(&container).unwrap()
}

// ---------------------------------------------------------------------------
// P12 bundle-test scaffolding — the synthetic pack fixtures shared by
// model_id_flow / unmodeled_pipeline (cleanup item 4: one home for the
// copy-dir helper, the x86 ABI-hash constant, the shared PASS fixture, and
// the 64 MiB big-stack `build_resolved` wrapper instead of per-file copies;
// `workspace_root`/`fresh_dir` are the pre-existing shared helpers above).
// ---------------------------------------------------------------------------

/// The x86_64-unknown-none ABI hash (compute_abi_hash(x86_64, MODINFO_VER=4));
/// every synthetic pack in these suites pins it via `expected_abi_hash`.
pub const X86_NONE_ABI_HASH: u64 = 0x50FB_AC4F_4E87_016C;

/// Recursively copy `src` into `dst`.
pub fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// The shared single-module PASS fixture (no obligations; modeled/unmodeled
/// pipeline tests both build it).
pub const BUNDLE_MAIN_MOD: &str =
    "module Main;\nimport platform/testio { testio.write-byte };\n: main ( -- i64 ) \
     83 testio.write-byte 10 testio.write-byte 0 ;\nexport { main };\nend;\n";

/// Run a **static** `build_resolved` under the synthetic pack `pack_name`
/// with the given policy, on the big-stack thread (the graph resolver's deep
/// parse frames exceed the 2 MiB default test-thread stack — the shared
/// convention the per-file copies used). `out` is `<dir>/out`.
pub fn big_stack_static_build(
    dir: &Path,
    pack_name: &str,
    policy: tyu::args::VerifyPolicy,
    input: &Path,
) -> Result<tyu::build::BuildOutcome, tyu::error::TyuError> {
    let build_dir = dir.to_path_buf();
    let build_input = input.to_path_buf();
    let build_pack_name = pack_name.to_string();
    let sysroot = workspace_root().join("sysroot");
    let build_out = dir.join("out");
    let closure_out = build_out.clone();
    let closure_sysroot = sysroot;
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let selection =
                tyu::platform::resolve_platform_selection(&build_dir, &build_pack_name, None)
                    .expect("selection");
            let target = selection.target;
            let ctx = tyu::build::BuildContext {
                target,
                out_dir: closure_out,
                platform_selection: Some(selection),
            };
            let args = tyu::args::BuildArgs {
                target,
                platform: Some(build_pack_name),
                isa: None,
                input: build_input,
                include_dirs: Vec::new(),
                sysroot: Some(closure_sysroot),
                out_dir: build_out,
                profile: None,
                feature_set: codegen_core::FeatureSet::all(),
                mode: Some(tyu::args::BuildMode::Static),
                metal_sign_key: None,
                metal_kek: None,
                metal_encrypt_mode: None,
                verbose: false,
                verify: tyu::args::VerifyMode::On,
                verify_policy: policy,
                verify_manifest: None,
                elide_stack_guards: false,
                verify_tool: None,
                proven_no_candidates: false,
            };
            tyu::build::build_resolved(&args, ctx)
        })
        .expect("spawn big-stack build thread")
        .join()
        .expect("build thread")
}

// ---------------------------------------------------------------------------
// LoaderHarness — shared loader + executor for contract and E2E tests
// ---------------------------------------------------------------------------

/// A reusable loader harness that encapsulates platform config and provides
/// `load` and `load_and_run` methods.
///
/// Builder pattern: `LoaderHarness::new(abi_hash).tier_one(key).with_kek(kek)`
/// then call `load` or `load_and_run` with a parsed container.
///
/// Each call creates its own platform, symbol map, and loaded-set internally
/// (no persistent state that borrows from container data), so the harness can
/// be reused across multiple containers.
pub struct LoaderHarness {
    abi_hash: u64,
    sign_key: [u8; 64],
    sign_key_len: usize,
    trust_level: TrustLevel,
    kek: [u8; 32],
    kek_set: bool,
}

impl LoaderHarness {
    /// Create a new harness with a given expected ABI hash and TrustLevel Zero.
    pub fn new(expected_abi_hash: u64) -> Self {
        LoaderHarness {
            abi_hash: expected_abi_hash,
            sign_key: [0u8; 64],
            sign_key_len: 0,
            trust_level: TrustLevel::Zero,
            kek: [0u8; 32],
            kek_set: false,
        }
    }

    /// Set the platform to TrustLevel One with the given HMAC signing key.
    pub fn tier_one(mut self, sign_key: &[u8; 32]) -> Self {
        let n = sign_key.len().min(64);
        self.sign_key[..n].copy_from_slice(&sign_key[..n]);
        self.sign_key_len = n;
        self.trust_level = TrustLevel::One;
        self
    }

    /// Set the KEK for encrypted-module decryption.
    pub fn with_kek(mut self, kek: &[u8; 32]) -> Self {
        self.kek = *kek;
        self.kek_set = true;
        self
    }

    /// Build the platform from the stored configuration.
    fn build_platform(&self) -> HostedLoaderPlatform {
        let mut plat = HostedLoaderPlatform::new(self.abi_hash);
        if self.sign_key_len > 0 {
            plat = plat.with_key(&self.sign_key[..self.sign_key_len], self.trust_level);
        }
        if self.kek_set {
            plat = plat.with_kek(&self.kek);
        }
        plat
    }

    /// Create a fresh symbol map with runtime stubs registered.
    fn fresh_map(ds_page_addr: usize) -> SymMap<'static, 256> {
        let mut map: SymMap<'static, 256> = SymMap::new();
        register_test_runtime_symtab(&mut map, ds_page_addr);
        map
    }

    /// Load a container, returning its error code or `Ok(())`.
    ///
    /// Each call uses a fresh platform and symbol map (no persistent loaded-set,
    /// so repeated calls for the same module will not trigger
    /// `E_MODULE_ALREADY_LOADED`).
    pub fn load(&self, c: &Container) -> Result<(), u32> {
        let mut plat = self.build_platform();
        let bsize = (c.code().len() + c.rodata().len() + c.data().len() + 4095) & !4095;
        plat.reserve(bsize).map_err(|_| 1u32)?;
        let ds_page = allocate_runtime_page();
        let mut map = Self::fresh_map(ds_page);
        let mut set = loader_core::load::LoadedSet::<64>::new();
        load_module(
            c,
            &mut plat,
            &mut map,
            &mut set,
            &mut ApertureRegistry::new(),
        )?;
        Ok(())
    }

    /// Load a container, call `main`, and return its value.
    ///
    /// Uses the DS register convention (r15 = ds_base, r14 = ds_limit).
    /// The return value is read from the data stack after `main` returns
    /// (matching the hosted runtime convention: `sub r15, 8; mov rax, [r15]`).
    pub fn load_and_run(&self, c: &Container) -> Result<i64, u32> {
        let mut plat = self.build_platform();
        let bsize = (c.code().len() + c.rodata().len() + c.data().len() + 4095) & !4095;
        plat.reserve(bsize).map_err(|_| 1u32)?;
        let ds_page = allocate_runtime_page();
        let mut map = Self::fresh_map(ds_page);
        let mut set = loader_core::load::LoadedSet::<64>::new();
        let _loaded = load_module(
            c,
            &mut plat,
            &mut map,
            &mut set,
            &mut ApertureRegistry::new(),
        )?;

        let main_sym = map.lookup_by_name(b"main").ok_or(0u32)?;
        let code_base = main_sym.addr;

        const DS_SIZE: usize = 65536;
        let ds_buf = vec![0u8; DS_SIZE];
        let ds_base = ds_buf.as_ptr() as u64;
        let ds_limit = ds_base + DS_SIZE as u64;
        let result: i64;
        unsafe {
            core::arch::asm!(
                "mov r15, {base}",
                "mov r14, {limit}",
                "call {fn}",
                "sub r15, 8",
                "mov rax, [r15]",
                base = in(reg) ds_base,
                limit = in(reg) ds_limit,
                fn = in(reg) code_base,
                out("rax") result,
                out("r15") _, out("r14") _,
                out("rcx") _, out("rdx") _, out("rsi") _, out("rdi") _,
            );
        }
        Ok(result)
    }
}

// ---------------------------------------------------------------------------
// fasm exec-bit normalization
// ---------------------------------------------------------------------------

/// fasm versions disagree on whether an ELF-executable output gets the exec
/// bit (1.73.35 sets it, 1.73.34/1.73.32 do not). The hosted pipeline's
/// outputs are run directly by tests, so normalize here (S9 audit finding).
pub(crate) fn set_exec(path: &std::path::Path) {
    let mut perms = std::fs::metadata(path).unwrap().permissions();
    use std::os::unix::fs::PermissionsExt;
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms).unwrap();
}

// ---------------------------------------------------------------------------
// Self-tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harness_loads_plaintext_and_runs() {
        if !exe("tyu-compiler").is_file() {
            eprintln!("SKIP: tyu-compiler not built (run `cargo build -p tyu-compiler`)");
            return;
        }

        let dir = fresh_dir("harness_self_test");
        let source = "module Main;\n: main ( -- i64 ) 42 ;\nexport { main };\nend;\n";
        let lmod_path = compile_and_pack(source, &dir);
        let raw = std::fs::read(&lmod_path).unwrap();
        let container = Container::parse(&raw).unwrap();
        let h = LoaderHarness::new(container.header().abi_hash);
        let result = h.load_and_run(&container).unwrap();
        assert_eq!(result, 42, "harness must return main's value (42)");
    }

    #[test]
    fn harness_load_returns_ok_on_valid_module() {
        if !exe("tyu-compiler").is_file() {
            eprintln!("SKIP: tyu-compiler not built (run `cargo build -p tyu-compiler`)");
            return;
        }

        let dir = fresh_dir("harness_load_ok");
        let source = "module Main;\n: main ( -- i64 ) 0 ;\nexport { main };\nend;\n";
        let lmod_path = compile_and_pack(source, &dir);
        let raw = std::fs::read(&lmod_path).unwrap();
        let container = Container::parse(&raw).unwrap();
        let h = LoaderHarness::new(container.header().abi_hash);
        assert!(
            h.load(&container).is_ok(),
            "valid module must load successfully"
        );
    }
}
