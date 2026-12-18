// The CodegenBackend trait and its associated error type are defined in the
// codegen-core crate, which is the shared interface library for all target
// backend crates. Re-exported here for use within tyu-compiler.
pub use codegen_core::{CodegenBackend, CodegenError};

use codegen_arm::ArmThumbBackend;
use codegen_riscv::RiscVBackend;
use codegen_wasm::WasmBackend;
use codegen_x86_64::X86_64HostedBackend;
use ir as lir;

/// Enum dispatch wrapper: allows using any backend through a single
/// `CodegenBackend` impl without heap allocation.
// `large_enum_variant`: boxing the backend variants would heap-allocate,
// defeating the allocation-free dispatch this wrapper exists to provide.
#[allow(clippy::large_enum_variant)]
pub enum Backend<'a> {
    X86(X86_64HostedBackend<'a>),
    Arm(ArmThumbBackend<'a>),
    RiscV(RiscVBackend<'a>),
    Wasm(WasmBackend<'a>),
}

impl<'a> CodegenBackend for Backend<'a> {
    fn emit_prelude(&mut self) -> Result<(), CodegenError> {
        match self {
            Backend::X86(b) => b.emit_prelude(),
            Backend::Arm(b) => b.emit_prelude(),
            Backend::RiscV(b) => b.emit_prelude(),
            Backend::Wasm(b) => b.emit_prelude(),
        }
    }

    fn emit_word(&mut self, w: &lir::Word) -> Result<(), CodegenError> {
        match self {
            Backend::X86(b) => b.emit_word(w),
            Backend::Arm(b) => b.emit_word(w),
            Backend::RiscV(b) => b.emit_word(w),
            Backend::Wasm(b) => b.emit_word(w),
        }
    }

    fn emit_postlude(&mut self) -> Result<(), CodegenError> {
        match self {
            Backend::X86(b) => b.emit_postlude(),
            Backend::Arm(b) => b.emit_postlude(),
            Backend::RiscV(b) => b.emit_postlude(),
            Backend::Wasm(b) => b.emit_postlude(),
        }
    }

    fn emit_extern_word(&mut self, name: &[u8]) -> Result<(), CodegenError> {
        match self {
            Backend::X86(b) => CodegenBackend::emit_extern_word(b, name),
            Backend::Arm(b) => CodegenBackend::emit_extern_word(b, name),
            Backend::RiscV(b) => CodegenBackend::emit_extern_word(b, name),
            // wasm: imports are the module's own §6.7 surface — no extrn
            // declarations (the trait default is the no-op).
            Backend::Wasm(b) => CodegenBackend::emit_extern_word(b, name),
        }
    }

    fn set_expected_abi_hash(&mut self, hash: u64) {
        match self {
            Backend::X86(b) => b.set_expected_abi_hash(hash),
            Backend::Arm(b) => b.set_expected_abi_hash(hash),
            Backend::RiscV(b) => b.set_expected_abi_hash(hash),
            Backend::Wasm(_) => {}
        }
    }

    // P4: the mmio-bounds elision signal is an x86-only concern (ARM/RISC-V
    // carry no emulated-aperture checks — §3.1 C7); the other backends use
    // the trait's no-op default.
    fn set_mmio_checks_discharged(&mut self, elide: bool) {
        if let Backend::X86(b) = self {
            b.set_mmio_checks_discharged(elide);
        }
    }

    // Slice P7 (Q5/FR-11): the x86 data-stack guard is the only elidable C8
    // site; ARM/RISC-V word-entry guards are native-stack geometry, out of
    // scope (§2) — they keep the trait's no-op default.
    fn set_ds_guards_elided(&mut self, elide: bool) {
        if let Backend::X86(b) = self {
            b.set_ds_guards_elided(elide);
        }
        // Wasm: no data-stack guards to elide (§2 native-stack geometry is
        // out of scope; the wasm module's slots are wasm locals).
    }
}
