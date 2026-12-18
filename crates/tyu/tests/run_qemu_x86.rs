//! Tests for `tyu run` on x86_64-unknown-none (QEMU).
//!
//! R-1: pass, fail-marker, no-completion (with completed assertion).
//! R-2: deterministic hang detection (no TCO dependency).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use codegen_core::Target;
use tyu::runner::Runner;
use tyu::test_helpers::*;

fn build_x86_image(src: &str, dir: &Path, label: &str) -> PathBuf {
    let main_mod = dir.join(format!("{}.mod", label));
    std::fs::write(&main_mod, src).unwrap();
    let out_dir = dir.join(label);

    let status = Command::new(env!("CARGO"))
        .current_dir(workspace_root())
        .args(["build", "-q", "-p", "tyu-compiler"])
        .status()
        .expect("cargo build");
    assert!(status.success(), "cargo build failed");

    let sysroot = workspace_root().join("sysroot");
    let output = Command::new(tyu_exe())
        .args([
            "build",
            "--mode=static",
            "--target=x86_64-unknown-none",
            &format!("--sysroot={}", sysroot.display()),
            &format!("--out-dir={}", out_dir.display()),
            &main_mod.to_string_lossy(),
        ])
        .output()
        .expect("tyu build");

    if !output.status.success() {
        panic!(
            "tyu build failed for {}:\n{}",
            label,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    out_dir.join("Main.lmod")
}

fn run_platform_x86(src: &str, dir: &Path, label: &str) -> std::process::Output {
    let main_mod = dir.join(format!("{}.mod", label));
    std::fs::write(&main_mod, src).unwrap();
    let out_dir = dir.join(format!("{}_out", label));
    let sysroot = workspace_root().join("sysroot");

    let status = Command::new(env!("CARGO"))
        .current_dir(workspace_root())
        .args(["build", "-q", "-p", "tyu-compiler", "-p", "tyu"])
        .status()
        .expect("cargo build");
    assert!(status.success(), "cargo build failed");

    Command::new(tyu_exe())
        .current_dir(workspace_root())
        .args([
            "run",
            "--platform=x86_64-unknown-none",
            &format!("--sysroot={}", sysroot.display()),
            &format!("--out-dir={}", out_dir.display()),
            &main_mod.to_string_lossy(),
        ])
        .output()
        .expect("tyu run")
}

fn run_dynamic_x86(src: &str, dir: &Path, label: &str) -> (std::process::Output, PathBuf) {
    let main_mod = dir.join(format!("{}.mod", label));
    std::fs::write(&main_mod, src).unwrap();
    let out_dir = dir.join(format!("{}_dynamic_out", label));
    let sysroot = workspace_root().join("sysroot");

    let status = Command::new(env!("CARGO"))
        .current_dir(workspace_root())
        .args(["build", "-q", "-p", "tyu-compiler", "-p", "tyu"])
        .status()
        .expect("cargo build");
    assert!(status.success(), "cargo build failed");

    let output = Command::new(tyu_exe())
        .current_dir(workspace_root())
        .args([
            "run",
            "--mode=dynamic",
            "--target=x86_64-unknown-none",
            &format!("--sysroot={}", sysroot.display()),
            &format!("--out-dir={}", out_dir.display()),
            &main_mod.to_string_lossy(),
        ])
        .output()
        .expect("tyu run --mode=dynamic");
    (output, out_dir)
}

const PASS_MOD: &str = "\
module Main;\nimport platform/testio { testio.write-byte };\n\
: main ( -- i64 ) 83 testio.write-byte 10 testio.write-byte 0 ;\nexport { main };\nend;\n";

const FAIL_MOD: &str = "\
module Main;\nimport platform/testio { testio.write-byte };\n\
: main ( -- i64 ) 70 testio.write-byte 83 testio.write-byte 10 testio.write-byte 0 ;\nexport { main };\nend;\n";

const UART_TIME_MOD: &str = "\
module Main;\nimport platform/uart { platform.uart.init platform.uart.tx };\n\
import platform/time { platform.time.now_us };\n\
: main ( -- i64 ) 115200 as usize platform.uart.init 83 as u8 platform.uart.tx 10 as u8 platform.uart.tx platform.time.now_us drop 0 ;\n\
export { main };\nend;\n";

const NO_COMPLETION_MOD: &str = "\
module Main;\n: main ( -- i64 ) 0 ;\nexport { main };\nend;\n";

// ---------------------------------------------------------------------------
// R-1: pass, fail-marker, no-completion
// ---------------------------------------------------------------------------

#[test]
fn run_qemu_pass() {
    if !require_tools(&["tyu-compiler", "fasm", "ld", "qemu-system-x86_64"]) {
        return;
    }
    let dir = temp_dir("pass");
    let image = build_x86_image(PASS_MOD, &dir, "pass");
    let runner = Target::X86_64UnknownNone.spec().qemu.unwrap();
    let outcome = Runner::Qemu(runner)
        .run_static_artifact(&image, Duration::from_secs(10))
        .unwrap();
    assert!(!outcome.timed_out);
    assert_eq!(outcome.exit_code, 1);
    let s = harness_core::parse_output(&outcome.stdout);
    assert!(s.completed);
    assert_eq!(s.failures, 0);
}

#[test]
fn run_qemu_fail_marker() {
    if !require_tools(&["tyu-compiler", "fasm", "ld", "qemu-system-x86_64"]) {
        return;
    }
    let dir = temp_dir("fail");
    let image = build_x86_image(FAIL_MOD, &dir, "fail");
    let runner = Target::X86_64UnknownNone.spec().qemu.unwrap();
    let outcome = Runner::Qemu(runner)
        .run_static_artifact(&image, Duration::from_secs(10))
        .unwrap();
    let s = harness_core::parse_output(&outcome.stdout);
    assert!(s.failures > 0);
    assert!(
        s.completed,
        "R-1: fail-marker test must still report completion (S\\n)"
    );
}

#[test]
fn run_qemu_uart_time_words() {
    if !require_tools(&["tyu-compiler", "fasm", "ld", "qemu-system-x86_64"]) {
        return;
    }
    let dir = temp_dir("uart_time");
    let image = build_x86_image(UART_TIME_MOD, &dir, "uart_time");
    let runner = Target::X86_64UnknownNone.spec().qemu.unwrap();
    let outcome = Runner::Qemu(runner)
        .run_static_artifact(&image, Duration::from_secs(10))
        .unwrap();
    assert!(!outcome.timed_out);
    let s = harness_core::parse_output(&outcome.stdout);
    assert!(
        s.completed,
        "uart/time smoke test must report completion (S\\n)"
    );
    assert_eq!(s.failures, 0);
}

#[test]
fn run_qemu_no_completion() {
    if !require_tools(&["tyu-compiler", "fasm", "ld", "qemu-system-x86_64"]) {
        return;
    }
    let dir = temp_dir("nocomplete");
    let image = build_x86_image(NO_COMPLETION_MOD, &dir, "nocomplete");
    let runner = Target::X86_64UnknownNone.spec().qemu.unwrap();
    let outcome = Runner::Qemu(runner)
        .run_static_artifact(&image, Duration::from_secs(10))
        .unwrap();
    let s = harness_core::parse_output(&outcome.stdout);
    assert!(!s.completed);
}

#[test]
fn run_platform_x86_uses_resolved_target() {
    if !require_tools(&["tyu-compiler", "fasm", "ld", "qemu-system-x86_64"]) {
        return;
    }
    let dir = temp_dir("platform_run");
    let output = run_platform_x86(PASS_MOD, &dir, "platform_run");
    assert!(
        output.status.success(),
        "platform run must succeed with resolved QEMU target:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn run_qemu_dynamic_loads_lmod_from_modpack() {
    if !require_tools(&["tyu-compiler", "fasm", "ld", "qemu-system-x86_64", "nm"]) {
        return;
    }
    let dir = temp_dir("dynamic_modpack");
    let (output, out_dir) = run_dynamic_x86(PASS_MOD, &dir, "dynamic_modpack");
    assert!(
        output.status.success(),
        "dynamic run must succeed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        out_dir.join("image.elf").exists(),
        "dynamic firmware missing"
    );
    assert!(out_dir.join("Main.lmod").exists(), "packed lmod missing");
    assert!(
        out_dir.join("modpack_generated.o").exists(),
        "modpack object missing"
    );

    let nm = Command::new("nm")
        .arg(out_dir.join("image.elf"))
        .output()
        .expect("nm image.elf");
    assert!(nm.status.success(), "nm failed");
    let symbols = String::from_utf8_lossy(&nm.stdout);
    assert!(
        !symbols.contains("w_1f5962a2ce9803c8"),
        "dynamic firmware must not statically link app main"
    );
}

// ---------------------------------------------------------------------------
// R-2: Deterministic hang detection
// ---------------------------------------------------------------------------
//
// Uses a counted loop that never reaches its terminating condition.
// No recursion (no TCO dependency).  The QEMU process genuinely does
// not terminate, so the 500 ms timeout expires and timed_out == true.

const HANG_MOD: &str = "\
module Main;\n\
: main ( -- i64 ) 0 [ ] loop drop 0 ;\n\
export { main };\nend;\n";

#[test]
fn run_qemu_hang_detected() {
    if !require_tools(&["tyu-compiler", "fasm", "ld", "qemu-system-x86_64"]) {
        return;
    }
    let dir = temp_dir("hang");
    let image = build_x86_image(HANG_MOD, &dir, "hang");
    let runner = Target::X86_64UnknownNone.spec().qemu.unwrap();
    let outcome = Runner::Qemu(runner)
        .run_static_artifact(&image, Duration::from_millis(500))
        .unwrap();
    assert!(
        outcome.timed_out,
        "R-2: program must time out, got exit_code={}",
        outcome.exit_code
    );
    let s = harness_core::parse_output(&outcome.stdout);
    assert!(
        !s.completed,
        "R-2: timed-out program must not report completion"
    );
}
