//! Static verification subsystem for Tyu (PLAN-VERIFY-1,
//! `devdocs/plans/static-verification.md`).
//!
//! The verifier converts the toolchain's language-invariant runtime checks
//! into proof obligations, discharges what is provable, and leaves runtime
//! checks exactly for the open residue. This crate is the pure core: data
//! models and algorithms, no I/O.
//!
//! Dependency direction (static-verification.md §5): `ir` → `verifier` →
//! (`semantics`, `tyu-compiler`) → `tyu`. This crate MUST NOT depend on `semantics`
//! or `tyu-compiler`; it knows only `ir` and its own model, so external tool authors
//! can reuse its types and codecs without the compiler.
//!
//! Currently implemented:
//! - slice P1: the normative IR op semantics table ([`semantics`]) that every
//!   later slice proves against;
//! - slice P2: the obligation model ([`model`]) and `.obl.json` codecs
//!   ([`codec`]) for the C1–C3 subtype-range sites;
//! - PLAN-VERIFY-3 P1: the canonical statement encoder ([`stmt`]) — the
//!   hash-bound object (`tyu.stmt/1.0`) a developer's proof binds to, plus
//!   the `.obl.json` v2 growth (intent, assumption edges, cycles, target/
//!   model relativity; see `devdocs/plans/developer-proof-pipeline.md`).
//! - PLAN-VERIFY-3 P2: the parameterized reference semantics — verifier-local
//!   target identity ([`target`]), the memory-model boundary ([`mem`]), the
//!   promoted program generator ([`gen`]), and the width-relative
//!   `(TargetSpec, MemModel)` threading through [`interp`].
//! - PLAN-VERIFY-3 P3: the port exporter ([`export`]) — renders the Lean 4
//!   port's generated data layer (op enum, semantics table, target records,
//!   memory-model interfaces) with an exhaustive row registry, byte-drift-
//!   locked against the committed `verification/ports/lean/` files.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

/// The bundle model-artifact geometry reader (P12.2): the single
/// `[memory] ram` parser shared by the evidence chain and the Lean-instance
/// pin (cleanup item 3).
pub mod bundle;
pub mod codec;
pub mod export;
pub mod gen;
pub mod interp;
pub mod interval;
pub mod mem;
pub mod model;
/// The device-refinement binding surface (P13.1, §Q13): the shared
/// register-matching + `tyu.refinements/1` context document writers/readers
/// used by the Rust digest verifier and (via the rendered manifest) the
/// port's `gen` renderer.
pub mod refinements;
pub mod report;
pub mod semantics;
/// The source-fragment interpreter (`test-util` feature only): the frozen
/// progenitor of `crates/wasm-repl` (PLAN-WASM-1 DEC-1, §Q1). It is a
/// documented test-only surface like `testutil`; nothing in the production
/// pipeline consumes it, and it must not compile into a production build.
/// Its tests live in `tests/cross_surface.rs` and `tests/fragment_vectors.rs`
/// and are likewise `test-util`-gated — run them with
/// `cargo test -p tyu-verifier --features test-util`.
#[cfg(feature = "test-util")]
pub mod src_interp;
pub mod stmt;
pub mod svcvec;
pub mod target;
/// Test-fixture builders (`test-util` feature only; `#[doc(hidden)]`).
#[cfg(feature = "test-util")]
#[doc(hidden)]
pub mod testutil;
pub mod verdict;
