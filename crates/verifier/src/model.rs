//! The obligation model (static-verification.md §6.1, slice P2).
//!
//! An *obligation* is the proof object for one language-invariant runtime
//! check site: `(id, kind, site, formula, assumptions, meta)`. tyu-compiler extracts
//! one record per site of classes C1–C7 regardless of discharge status; the
//! artifact interface — not any particular prover — is the product (Q1).
//!
//! Identity and stability (Q3, FR-9): the canonical id is
//! `"<module>::<word>::<kind>::<occurrence>"` where occurrence is the ordinal
//! among same-kind sites within the word in deterministic lowering order. Ids
//! NEVER derive from source spans. `id_hash` is FNV-1a-64 of the canonical id
//! (hex, 16 chars) — the cache key of record (Q3).
//!
//! Dependency direction (§5): this module knows only `ir` + its own model. A
//! `SubtypeInfo`-shaped fact enters via [`ExtractionCtx::push_subtype_fact`],
//! never via a `semantics` type.
//!
//! **No `serde`.** The prebuilt `alloc` rlib carries unwinding landing pads in
//! its serialization machinery (`String::from_utf8_lossy`,
//! `alloc::fmt::format`), which the hosted `#![no_std]` binaries'
//! `-nodefaultlibs` link cannot resolve; feature-unifying `serde` with the
//! std-flavored `serde` that `tyu` uses would put `std` in the `tyu-compiler` binary
//! graph (duplicate `panic_impl`). The codecs therefore live in [`crate::codec`]
//! as hand-rolled, deterministic JSON — no serialization dependency at all.

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use ir::{EffectSet, High, StackBound};

/// Schema identifier of `.obl.json` artifacts (`tyu.obl/v2`).
///
/// v1 → v2 (PLAN-VERIFY-3 P1.2, §13): v2 adds the statement-schema version,
/// the `(target, platform, model_semantics)` identity fields, per-word IR
/// text + block count, per-obligation `intent` (§Q17), the `assumptions`
/// member now carrying the §Q7 assumption edges (the v1 trusted-facts list
/// is gone — its content is derivable from the formula), and `cycles`
/// (§Q9). v1 artifacts fail E6400 (schema-version mismatch) — the compat
/// break is owned, per §13.
pub const OBL_SCHEMA: &str = "tyu.obl/v2";

/// The model-semantics identity of a bundle with no model semantics
/// (`§Q15`): loadable, runnable, testable — and uncertifiable.
pub const MODEL_UNMODELED: &str = "unmodeled";

/// The concurrency-service modeling declaration of a bundle that does NOT
/// model its services (PLAN-VERIFY-3 §Q14/§6.7, P15.1): the `"unmodeled"`
/// half of the closed set `{unmodeled, abstract-atomic}` carried by the
/// statement relativism. Service-bearing words under this declaration are
/// fail-closed `open` with the `service-unmodeled` witness (§Q14).
pub const CONCURRENCY_UNMODELED: &str = "unmodeled";

/// The concurrency-service modeling declaration of a bundle that models its
/// services as **atomic abstract transitions** on an abstract global state
/// (PLAN-VERIFY-3 §Q14 option (b), P15): channel FIFO maps, a task table,
/// and a monotone clock — the `Tyu/Services.lean` model of the port.
pub const CONCURRENCY_ABSTRACT_ATOMIC: &str = "abstract-atomic";

/// Hard read-side cap for `.obl.json` artifacts (static-verification.md NFR-5;
/// enforced at encode and at read).
pub const OBL_ARTIFACT_MAX_BYTES: usize = 16 * 1024 * 1024;

/// PLAN-VERIFY-3 §6.1 (P1.2): per-word IR cap (8 KiB) — enforced at encode
/// (E6401-class fail-closed). The statement pipeline binds every statement of
/// a word against this text; a word past the bound cannot be carried.
pub const WORD_IR_MAX_BYTES: usize = 8 * 1024;

/// Obligation classes (Q2). Closed, versioned enum: adding a member is a
/// schema change (`tyu.obl/v2`) because the `kind` string serializes into the
/// artifact and external tools match on it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// A value of a subtype-typed place must lie in its declared range.
    SubtypeRange,
    /// A `needs` predicate must hold at a call site.
    ContractPre,
    /// An `ensures` predicate must hold at return.
    ContractPost,
    /// A context's data-stack peak must fit its `bounded-stack(N)` grant.
    StackBudget,
    /// An MMIO emulated-aperture access must stay within the aperture.
    MmioBounds,
}

impl Kind {
    /// Number of obligation classes; the extraction occurrence counters are
    /// indexed by this.
    pub const COUNT: usize = 5;

    pub const fn idx(self) -> usize {
        match self {
            Kind::SubtypeRange => 0,
            Kind::ContractPre => 1,
            Kind::ContractPost => 2,
            Kind::StackBudget => 3,
            Kind::MmioBounds => 4,
        }
    }

    /// The canonical kind string used in ids and the artifact.
    pub const fn as_str(self) -> &'static str {
        match self {
            Kind::SubtypeRange => "subtype-range",
            Kind::ContractPre => "contract-pre",
            Kind::ContractPost => "contract-post",
            Kind::StackBudget => "stack-budget",
            Kind::MmioBounds => "mmio-bounds",
        }
    }

    /// Parse the canonical kind string (artifact reader). The text `_`/`-`
    /// spelling MUST stay in sync with `as_str`.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Option<Kind> {
        Some(match s {
            "subtype-range" => Kind::SubtypeRange,
            "contract-pre" => Kind::ContractPre,
            "contract-post" => Kind::ContractPost,
            "stack-budget" => Kind::StackBudget,
            "mmio-bounds" => Kind::MmioBounds,
            _ => return None,
        })
    }
}

/// Formula provenance metadata (Q2/P2): whether the formula references values
/// the artifact can vouch for, or is a placeholder awaiting P5's interval
/// engine. `Opaque` formulas are dischargeable by no one — an honest
/// placeholder, never a silent proof.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Provenance {
    /// Formula references exact word inputs/outputs (`in.i` / `out.i`).
    Direct,
    /// Formula carries `$top` placeholders — no trusted value path (v1 casts).
    Opaque,
}

impl Provenance {
    pub const fn as_str(self) -> &'static str {
        match self {
            Provenance::Direct => "direct",
            Provenance::Opaque => "opaque",
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Option<Provenance> {
        match s {
            "direct" => Some(Provenance::Direct),
            "opaque" => Some(Provenance::Opaque),
            _ => None,
        }
    }
}

/// OEL (Obligation Expression Language) value expressions (Q2, §6.3).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Oel {
    /// A bound variable: word input `in.i`, word output `out.i`, or the
    /// opaque placeholder `$top`.
    Var { name: String },
    /// A narrowing cast — provenance metadata plus the from/to type names.
    /// The abstract transfer for this node is P5's concern (§7.2).
    Cast {
        from: String,
        to: String,
        arg: Box<Oel>,
    },
}

/// A contract predicate reference (slice P6, Q2/Q6/Q7): the callee-module-
/// local predicate word a `needs`/`ensures` clause names. The record's copy
/// transcludes the predicate's serialized IR (op-text, one line per op) plus
/// its hash, so an external tool never needs the callee's source (Q2
/// tradeoff: self-contained records, duplicated bytes — bounded by the
/// E3314 size cap). `ir_hash` is the Fnv-1a of the IR text; a reader
/// comparing it against the callee's current `.obl.json` `facts.predicates`
/// detects stale interfaces (E6413, Q7).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PredicateRef {
    /// The predicate's defining module (the callee module for imported
    /// contracts; the module itself for `contract-post`). Empty until the
    /// driver's transclusion pass resolves it.
    pub module: String,
    /// The predicate word's name, callee-module-local.
    pub name: String,
    /// Transcluded IR op-text lines (canonical printer from §6.3/`--emit=ir`).
    pub ir: Vec<String>,
    /// Fnv-1a of the transcluded IR text (hex, 16 chars).
    pub ir_hash: String,
}

/// Obligation head predicates (Q2). `InRange(value, lo, hi)` is the head every
/// subtype-range site lowers to — the exact predicate `emit_subtype_range_trap`
/// implements at runtime. `OffsetLE(off, width, size)` is the head every
/// emulated-aperture MMIO access lowers to — the exact predicate the x86
/// `emit_mmio_bounds_check` implements (slice P3, Q8). `PredicateHolds`
/// (slice P6) is a contract clause: the transcluded predicate run over `args`
/// (`in.i` / `out.i` bound vars, or `$top` where the caller-side provenance
/// is opaque).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Formula {
    InRange {
        value: Oel,
        lo: i64,
        hi: i64,
    },
    /// `off` is the aperture-relative byte offset of the access. `None`
    /// means the offset is not compile-time known (future dynamic-offset
    /// accesses) — such an obligation is open by construction.
    OffsetLE {
        off: Option<u32>,
        width: u32,
        size: u32,
    },
    /// A contract predicate must hold: `needs` at a call site
    /// (`contract-pre`) or `ensures` at return (`contract-post`). `args`
    /// binds the predicate's stack inputs (caller-side provenance; `$top`
    /// where opaque).
    PredicateHolds {
        pred: PredicateRef,
        args: Vec<Oel>,
    },
}

/// The developer-facing claim surface (PLAN-VERIFY-3 §Q17, P1.2): what the
/// obligation is *about*, in the developer's words. Synthesized per kind when
/// the source carries no `intent "…"` clause (`authored = false`), or parsed
/// from the clause verbatim (`authored = true`). The intent is for humans —
/// the kernel enforces the statement; the intent is only ever declared text
/// (Q17 tradeoff), surface-visible in diagnostics and the certification
/// package's claims section.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Intent {
    /// The claim text: the synthesized per-kind default or the developer's
    /// authored `intent "…"` string.
    pub label: String,
    /// The claim's subject when identifiable (a contract predicate name, the
    /// declarations a formula ranges over). Empty when not applicable.
    pub subject: String,
    /// `true` when `label` came from a developer-authored `intent "…"`
    /// clause; `false` when synthesized by the toolchain.
    pub authored: bool,
}

/// A cross-module assumption edge (§Q7 rule 1, P1.2): a dependency of this
/// obligation on *another* obligation's discharge — the caller-discharge
/// lowering's `contract-pre` → callee-`contract-pre` edge. The closure check
/// (T-CL, P8) walks these; a cycle is malformed, an unresolved edge keeps the
/// dependent obligation open. Serialized as the obligation's `assumptions`
/// member (§6.1) — the v1 trusted-facts member went away in v2: everything
/// it carried is derivable from the formula, so the schema keeps the one
/// load-bearing dependency record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssumptionEdge {
    /// The assumed obligation's canonical id, plus the module that owns it.
    Obligation { id: String, module: String },
    /// The conservative fallback: the emitted runtime check IS the discharge
    /// (no named obligation to reference). Serialized as the bare string
    /// `"runtime-check"` (§Q7).
    RuntimeCheck,
}

/// One cycle (nontrivial strongly-connected component) of a word's block CFG
/// (§Q9, P1.2): the structure the statement renderer inducts against when a
/// developer proves a loop-bearing word. `blocks` are `b<id>` names over the
/// word's block ids.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cycle {
    /// 1-based ordinal among the word's cycles (creation-order stable).
    pub index: u32,
    /// The SCC's block names (`b<id>`), ascending by id.
    pub blocks: Vec<String>,
}

/// Source span as *debug info only* — never part of an obligation's identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SpanInfo {
    /// 1-based line; 0 means "no source location" (compiler-generated site).
    pub line: u32,
    pub col: u32,
}

/// Structural obligation site (Q2/Q3).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Site {
    pub word: String,
    pub occurrence: u32,
    pub span: SpanInfo,
}

/// One obligation record (Q2, §6.1).
///
/// Field order is the schema order — the serializer writes fields in this
/// order, so the artifact's key order is fixed (Q11).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Obligation {
    pub id: String,
    pub id_hash: String,
    pub kind: Kind,
    pub site: Site,
    /// §Q17 (P1.2): the developer-facing claim — synthesized Default or
    /// authored `intent "…"`. Serialized before `formula` per §6.1.
    pub intent: Intent,
    pub formula: Formula,
    /// §Q7 rule 1 (P1.2): the obligation's cross-module assumption edges
    /// (caller-discharge dependencies). In v2 this is the `assumptions`
    /// member — the v1 trusted-facts list is gone (every fact it carried is
    /// derivable from the formula). Serialized after the formula.
    pub assumptions: Vec<AssumptionEdge>,
    /// §Q9 (P1.2): the word's cycle structure this obligation's site lives
    /// under (empty for loop-free words/quotation words).
    pub cycles: Vec<Cycle>,
    /// v1 transparency field (plan P2): distinguishes dischargeable-provenance
    /// formulas from `$top` placeholders. Appended so v1 writers remain
    /// readable by earlier consumers (readers skip unknown keys).
    pub provenance: Provenance,
}

/// Where a closed (discharged/assumed) verdict came from (slice P5 report
/// accounting: `verdict_sources` counts external-file vs in-tree courses).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerdictSource {
    /// The verdicts file (`--verdicts`) carried the record (external proof /
    /// human assumption).
    File,
    /// The in-tree discharger (interval engine or descriptor rule) decided.
    InTree,
}

/// The resolved build-time verdict of one obligation (slice P4/P5, §6.2/§7.4):
/// the emission decision record behind the verdicts echo and the report's
/// per-class accounting. Appended to [`ExtractionCtx`] in the exact order of
/// `OblSet::obligations` — one entry per record, same ordinals.
///
/// P7.2: carries the v2 `trust` class + closed `method` registry so the echo
/// (and the report's trust×method×surface accounting) is honest about *what
/// kind of evidence* discharged the site (§Q6).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedVerdict {
    pub id: String,
    pub id_hash: String,
    pub kind: Kind,
    pub status: crate::verdict::VerdictStatus,
    /// The v2 trust class of the discharge (§Q6).
    pub trust: crate::verdict::Trust,
    /// Discharged: the closed-registry discharge method (`descriptor`,
    /// `interval`, or a verdicts-file method).
    pub method: Option<crate::verdict::Method>,
    /// Assumed: the human justification recorded in the verdicts file.
    pub justification: Option<String>,
    /// P7.3 (FR-5): the recomputed `statement_hash` a `certificate`/`rederive`
    /// discharge bound against — the echo carries it so the record round-trips
    /// as a valid verdicts input (§6.3 REQUIRED for statement-binding methods,
    /// §7.4). `None` for non-binding methods, in-tree discharges, and open
    /// sites.
    pub statement_hash: Option<String>,
    /// Slice P5: the interval engine proved the site's value is *always*
    /// out of range — the check is retained and the site is reported
    /// `provably_failing` (never a discharge).
    pub provably_failing: bool,
    /// Slice P5: an open-reason for `no-open` diagnostics (FR-18 quality bar;
    /// e.g. `"value interval ⊤ ..."`).
    pub reason: Option<String>,
    /// Slice P5: the discharge source for the `verdict_sources` accounting.
    pub source: VerdictSource,
}

impl ResolvedVerdict {
    /// The diagnostic method string (`method: "interval"` etc.) for report
    /// rendering.
    pub fn method_str(&self) -> Option<&'static str> {
        self.method.map(|m| m.as_str())
    }
}

/// A declared word's computed facts (Q7, §6.1 `facts.words`): the stack-bound
/// triple, effect set, and divergence freedom. Compiler-computed, never
/// hand-declared — the implementation of abi-contract §7's `def_word` record
/// for separate compilation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WordFact {
    pub name: String,
    /// `StackBound::net` — net data-stack slot delta of the word.
    pub net: i16,
    /// `StackBound::wire_u32`: peak slots, or `0xFFFF_FFFF` when `top`.
    pub high: u32,
    /// True when the word has no finite stack bound (`High::Top`).
    pub top: bool,
    /// Declared/computed effects, in bit order (SUSPEND, INTERRUPT, DIVERGE,
    /// MMIO, ALLOC).
    pub performs: Vec<String>,
    /// True when the word cannot diverge (no self-recursive call in its
    /// closure).
    pub diverge_free: bool,
    /// P1.2: the word's canonical op-text (§6.3, the same text `--emit=ir`
    /// prints per word), newline-separated single string; ≤ 8 KiB
    /// (E6401-class fail-closed at the codec). The engine/anchor text every
    /// statement of the word relativizes against (`word_ir_hash` in
    /// `tyu.stmt/1.0`).
    pub ir: String,
    /// P1.2: the word's IR block count (`blocks: <n>`; §6.1).
    pub blocks: u32,
}

/// A module subtype declaration fact (`facts.subtypes`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubtypeFact {
    pub name: String,
    pub lo: i64,
    pub hi: i64,
}

/// A named contract-predicate word fact (`facts.predicates`, slice P6, Q7):
/// compiler-extracted, deterministic — the implementation of abi-contract
/// §7's `def_word` record for contract predicates under separate
/// compilation. `ir` transcludes the predicate body in the canonical op-text
/// form (§6.3, the same text `--emit=ir` prints); `ir_hash` is its Fnv-1a.
/// A caller matching `ir_hash` against `.def`-declared names detects stale
/// interfaces (E6413). If the module declares the predicate but the artifact
/// ships only a hash (no IR text — the `$top`-provenance fallback), `ir` is
/// empty and the hash covers the word's name only.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PredicateFact {
    pub name: String,
    pub ir: Vec<String>,
    pub ir_hash: String,
}

/// Module-level fact tables.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Facts {
    pub words: Vec<WordFact>,
    pub subtypes: Vec<SubtypeFact>,
    /// Slice P6: named contract-predicate words, in declaration order.
    pub predicates: Vec<PredicateFact>,
}

/// The complete `.obl.json` document (§6.1). Top-level key order:
/// `schema`, `semantics`, `stmt`, `module`, `target`, `platform`,
/// `model_semantics`, `abi_contract_version`, `facts`, `obligations` — fixed
/// by the writer (Q11).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OblSet {
    pub schema: String,
    pub semantics: String,
    /// Statement-schema version (`tyu.stmt/1.0`, §6.2) — the band rule's
    /// guardrail for statement stability (P1.2).
    pub stmt: String,
    pub module: String,
    /// The triple this artifact's obligations were extracted for (§Q3).
    pub target: String,
    /// The platform triple the build ran under (bundle identity). Until P12
    /// populates `platform.toml` model identity, this equals `target`.
    pub platform: String,
    /// Model-semantics identity — `tyu.model/<…>/<ver>` or `"unmodeled"`
    /// (§Q15). Populated from the platform pack from P12 on.
    pub model_semantics: String,
    /// The concurrency-service modeling declaration (§Q14, P15.1) — the
    /// bundle's `[model] concurrency` value (`"abstract-atomic"` or
    /// `"unmodeled"`). Part of the (target, model_semantics, concurrency)
    /// statement relativism: a service-bearing word's obligations are
    /// renderable against the services model only when the producing
    /// bundle carried `"abstract-atomic"` (the §Q14 fail-closed `open` /
    /// `service-unmodeled` rule otherwise). Additive member of `tyu.obl/v2`.
    pub concurrency: String,
    pub abi_contract_version: u32,
    pub facts: Facts,
    pub obligations: Vec<Obligation>,
}

/// Structural validation failures (P1.2 debt item — the *single* `validate()`
/// called at construction): an artifact whose records do not match the
/// canonical identity arithmetic is malformed, never silently tolerated.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OblError {
    /// `obligations[i].id` is not the canonical id recomputed from
    /// `(module, site.word, kind, occurrence)`.
    CanonicalIdMismatch { id: String, expected: String },
    /// `obligations[i].id_hash` is not `fnv1a64(id)` (hex, 16 chars).
    IdHashMismatch { id: String, expected: String },
}

impl OblSet {
    /// Validate every obligation's identity arithmetic: `id` must equal the
    /// canonical id and `id_hash` must equal `fnv1a64(id)`. The codec calls
    /// this before encode (fail-closed) and consumers may use it before use.
    pub fn validate(&self) -> Result<(), OblError> {
        for o in &self.obligations {
            let expected_id = canonical_id(
                &self.module,
                o.site.word.as_bytes(),
                o.kind,
                o.site.occurrence,
            );
            if o.id != expected_id {
                return Err(OblError::CanonicalIdMismatch {
                    id: o.id.clone(),
                    expected: expected_id,
                });
            }
            let expected_hash = format_hex(fnv1a64(o.id.as_bytes()));
            if o.id_hash != expected_hash {
                return Err(OblError::IdHashMismatch {
                    id: o.id.clone(),
                    expected: expected_hash,
                });
            }
        }
        Ok(())
    }
}

/// Accumulation state threaded through lowering by `for_each_ir_word` /
/// `build_ir_word`: per-module fact tables plus per-(word, kind) occurrence
/// ordinals (Q3). Obligation ids are built here — one canonical place, one
/// hash computation.
///
/// Slice P4 additions: the per-obligation [`ResolvedVerdict`] echo
/// (`resolved` — one entry per obligation, in record order), the per-word
/// MMIO elision bookkeeping that feeds the codegen skip flag and the
/// `emitted.mmio_bounds` accounting (Q8), and the emitted-contract-trap
/// counter behind the report's `emitted.contract` honesty field (FR-15).
pub struct ExtractionCtx {
    set: OblSet,
    /// Current word's canonical name (set by `begin_word`).
    word: Vec<u8>,
    /// Per-kind occurrence ordinals for the current word.
    counters: [u32; Kind::COUNT],
    /// P1.2: the obligation index at the start of the current word — the
    /// range `word_oblig_start..obligations.len()` is the word's records,
    /// which `attach_word_cycles` fills with the word's cycle structure.
    word_oblig_start: usize,
    /// P4: resolved verdicts, one per obligation record, push order.
    resolved: Vec<ResolvedVerdict>,
    /// P4: per-word MMIO elision state (Q8) — `word_mmio_open` is latched the
    /// moment any mmio-bounds obligation this word stays open; the codegen
    /// closure reads `word_mmio_all_discharged()` to arm the skip flag. The
    /// emitted-check COUNT lives in the driver (it observes the actual
    /// `emit_word` calls, quotation words included) — this is per-word state
    /// only.
    word_mmio_open: bool,
    /// P4: contract traps (needs/ensures) actually emitted — the honesty
    /// count behind the report's `emitted.contract` field (FR-15).
    contract_emitted: u32,
    /// P7.3 (FR-5): verdicts whose `statement_hash`/`(target, model)` no
    /// longer matches the current build — every such site is resolved open
    /// (check retained) and counted, surfaced as the E6421 staleness number
    /// in the echo's `stale_verdicts`.
    statement_stale: u32,
}

impl ExtractionCtx {
    /// Create a fresh extraction context for `module` with default identity:
    /// `target`/`platform` empty (filled by [`ExtractionCtx::set_identity`]
    /// once the driver knows the compile target) and
    /// `model_semantics = "unmodeled"` (§Q15 — the ID is overridden by the
    /// caller once the resolved pack's `[model]` id is known; P12 wired the
    /// bundle identity flow).
    pub fn new(module: &[u8]) -> Self {
        Self::new_with_identity(module, b"", b"", MODEL_UNMODELED.as_bytes())
    }

    /// Create a fresh context with the full statement relativity identity
    /// (`target`, `platform`, `model_semantics`; §Q3/§6.1). Concurrency
    /// defaults to `"unmodeled"` (§Q14: services unmodeled unless the hard
    /// set); the driver overrides it via [`ExtractionCtx::set_concurrency`]
    /// once the bundle's `[model] concurrency` declaration is resolved.
    pub fn new_with_identity(
        module: &[u8],
        target: &[u8],
        platform: &[u8],
        model_semantics: &[u8],
    ) -> Self {
        Self {
            set: OblSet {
                schema: OBL_SCHEMA.to_string(),
                semantics: crate::semantics::SEMANTICS_VERSION.to_string(),
                stmt: crate::stmt::STMT_SCHEMA.to_string(),
                module: utf8_lossy(module),
                target: utf8_lossy(target),
                platform: utf8_lossy(platform),
                model_semantics: utf8_lossy(model_semantics),
                concurrency: CONCURRENCY_UNMODELED.to_string(),
                abi_contract_version: ir::contract::ABI_CONTRACT_VERSION as u32,
                facts: Facts {
                    words: Vec::new(),
                    subtypes: Vec::new(),
                    predicates: Vec::new(),
                },
                obligations: Vec::new(),
            },
            word: Vec::new(),
            counters: [0; Kind::COUNT],
            word_oblig_start: 0,
            resolved: Vec::new(),
            word_mmio_open: false,
            contract_emitted: 0,
            statement_stale: 0,
        }
    }

    /// Set the statement relativity identity (§Q3) — called by the driver
    /// once the compile target is resolved (P1.2); no-op on an empty
    /// `target` (keeps the test-construction default).
    pub fn set_identity(&mut self, target: &[u8], platform: &[u8], model_semantics: &[u8]) {
        if !target.is_empty() {
            self.set.target = utf8_lossy(target);
        }
        if !platform.is_empty() {
            self.set.platform = utf8_lossy(platform);
        }
        self.set.model_semantics = utf8_lossy(model_semantics);
    }

    /// Set the bundle's concurrency-service modeling declaration (§Q14,
    /// P15.1) — the `[model] concurrency` value (`abstract-atomic` or
    /// `unmodeled`) carried by the artifact's statement relativism.
    pub fn set_concurrency(&mut self, concurrency: &[u8]) {
        self.set.concurrency = utf8_lossy(concurrency);
    }

    /// Start extracting for `word`: resets the per-word occurrence ordinals.
    /// Called once per declared word, before its lowering runs.
    pub fn begin_word(&mut self, word: &[u8]) {
        self.word = word.to_vec();
        self.counters = [0; Kind::COUNT];
        self.word_mmio_open = false;
        self.word_oblig_start = self.set.obligations.len();
    }

    /// The module's canonical name (the artifact's `module` field).
    pub fn current_module(&self) -> &str {
        &self.set.module
    }

    /// The current word's canonical name.
    pub fn current_word(&self) -> &[u8] {
        &self.word
    }

    /// Record one module subtype fact (iterated in declaration order).
    pub fn push_subtype_fact(&mut self, name: &[u8], lo: i64, hi: i64) {
        self.set.facts.subtypes.push(SubtypeFact {
            name: utf8_lossy(name),
            lo,
            hi,
        });
    }

    /// Record one named contract-predicate fact (slice P6, Q7): the
    /// predicate word's canonical name plus its transcluded IR op-text
    /// (`Some`) or a name-only hash record (`None` when the predicate is
    /// inline-extracted and the module does not name it).
    pub fn push_predicate_fact(&mut self, name: &[u8], ir: Option<Vec<String>>) {
        let ir = ir.unwrap_or_default();
        let ir_hash = if ir.is_empty() {
            // Name-only record (inline predicates): the hash covers the name.
            format_hex(fnv1a64(name))
        } else {
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for line in &ir {
                for &b in line.as_bytes() {
                    h ^= b as u64;
                    h = h.wrapping_mul(0x0000_0100_0000_01b3);
                }
                h ^= 0xff;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            format_hex(h)
        };
        self.set.facts.predicates.push(PredicateFact {
            name: utf8_lossy(name),
            ir,
            ir_hash,
        });
    }

    /// Record one declared word's computed facts, from its final IR word.
    /// The word-IR text and block count default to empty/0 — the driver's
    /// pipeline uses [`ExtractionCtx::push_word_fact_with_ir`].
    pub fn push_word_fact(&mut self, name: &[u8], bound: StackBound, performs: EffectSet) {
        self.push_word_fact_with_ir(name, bound, performs, "", 0);
    }

    /// Record one declared word's computed facts including the word's
    /// canonical op-text (§6.3) and block count (P1.2) — the substrate every
    /// statement of the word binds against (`word_ir_hash`).
    pub fn push_word_fact_with_ir(
        &mut self,
        name: &[u8],
        bound: StackBound,
        performs: EffectSet,
        ir: &str,
        blocks: u32,
    ) {
        let top = bound.high.is_top();
        let high = match bound.high {
            High::Slots(n) => n,
            High::Top => u32::MAX,
        };
        let mut effs: Vec<String> = Vec::new();
        for (bit, label) in EFFECT_NAMES {
            if performs.contains(bit) {
                effs.push((*label).to_string());
            }
        }
        self.set.facts.words.push(WordFact {
            name: utf8_lossy(name),
            net: bound.net,
            high,
            top,
            performs: effs,
            diverge_free: !performs.contains(EffectSet::DIVERGE),
            ir: ir.to_string(),
            blocks,
        });
    }

    /// Record one obligation at its extraction site. The occurrence ordinal is
    /// assigned here, deterministically (lowering order is deterministic).
    /// `assumptions` carries the trusted facts the formula relies on (T2) —
    /// empty for the C1–C3 subtype sites.
    ///
    /// Returns the canonical `(id, id_hash)` the site was recorded under —
    /// the caller resolves the verdict against it (P4: the emission decision
    /// consults `veverifier::verdict::Verdicts::lookup` then the in-tree
    /// rule) and pushes a matching [`ResolvedVerdict`] via
    /// [`ExtractionCtx::push_resolved`].
    pub fn record(
        &mut self,
        kind: Kind,
        formula: Formula,
        line: u32,
        col: u32,
        provenance: Provenance,
    ) -> (String, String) {
        let intent = default_intent(kind, "");
        self.record_with_intent(kind, formula, line, col, provenance, intent)
    }

    /// Record one obligation with an explicit intent (§Q17) — the authored or
    /// subject-identified claim the artifact carries in `intent`. Assumption
    /// edges are added after recording via
    /// [`ExtractionCtx::push_assumption_edge`] (they live at the transclusion
    /// site, not the extraction site).
    pub fn record_with_intent(
        &mut self,
        kind: Kind,
        formula: Formula,
        line: u32,
        col: u32,
        provenance: Provenance,
        intent: Intent,
    ) -> (String, String) {
        let occurrence = self.counters[kind.idx()];
        self.counters[kind.idx()] = occurrence.wrapping_add(1);
        let id = canonical_id(&self.set.module, &self.word, kind, occurrence);
        let id_hash = format_hex(fnv1a64(id.as_bytes()));
        self.set.obligations.push(Obligation {
            id_hash: id_hash.clone(),
            id: id.clone(),
            kind,
            site: Site {
                word: utf8_lossy(&self.word),
                occurrence,
                span: SpanInfo { line, col },
            },
            intent,
            formula,
            assumptions: Vec::new(),
            cycles: Vec::new(),
            provenance,
        });
        (id, id_hash)
    }

    /// Attach a caller-discharge assumption edge (P1.2, §Q7 rule 1) to the
    /// obligation recorded most recently.
    pub fn push_assumption_edge(&mut self, edge: AssumptionEdge) {
        if let Some(o) = self.set.obligations.last_mut() {
            if !o.assumptions.iter().any(|e| e == &edge) {
                o.assumptions.push(edge);
            }
        }
    }

    /// Fill the current word's obligations with its cycle structure (§Q9).
    /// `cycles` comes from [`compute_cycles`] over the word's final IR.
    /// Quotation words record no obligations, so a miss on the range is a
    /// no-op.
    pub fn attach_word_cycles(&mut self, cycles: Vec<Cycle>) {
        for o in self.set.obligations.iter_mut().skip(self.word_oblig_start) {
            o.cycles = cycles.clone();
        }
    }

    /// Append one resolved verdict (P4). MUST be called exactly once per
    /// `record`, immediately after it, so `resolved` stays index-aligned with
    /// `set.obligations`.
    pub fn push_resolved(&mut self, r: ResolvedVerdict) {
        self.resolved.push(r);
    }

    /// The resolved verdicts, in obligation record order.
    pub fn resolved(&self) -> &[ResolvedVerdict] {
        &self.resolved
    }

    // --- P4: MMIO elision state (Q8, per-word) ---

    /// Record one mmio-bounds access verdict for the current word: latches
    /// `open` (once any access stays open, the word's checks are all kept).
    pub fn note_mmio_verdict(&mut self, open: bool) {
        self.word_mmio_open |= open;
    }

    /// True when every mmio-bounds obligation recorded for the current word
    /// was discharged (vacuously true with no accesses). The codegen skip flag
    /// is armed from this — per-word granularity, never eliding an open site
    /// (FR-13).
    pub fn word_mmio_all_discharged(&self) -> bool {
        !self.word_mmio_open
    }

    // --- P4: emitted contract traps (report honesty, FR-15) ---

    /// Note one emitted contract trap (needs/ensures under the emission path).
    pub fn note_emitted_contract(&mut self) {
        self.contract_emitted = self.contract_emitted.saturating_add(1);
    }

    /// Contract checks that made it into the object (`emitted.contract`).
    pub fn contract_emitted(&self) -> u32 {
        self.contract_emitted
    }

    /// Note one FR-5 statement-stale verdict (P7.3): a consumed record whose
    /// `statement_hash`/`(target, model)` disagrees with the current build —
    /// the site stays open and counts toward the echo's `stale_verdicts`.
    pub fn note_statement_stale(&mut self) {
        self.statement_stale = self.statement_stale.saturating_add(1);
    }

    /// The FR-5 statement-stale count for this module (folded into the echo's
    /// `stale_verdicts` at driver time).
    pub fn statement_stale(&self) -> u32 {
        self.statement_stale
    }

    /// Borrow the completed set (for writing the artifact).
    pub fn set(&self) -> &OblSet {
        &self.set
    }

    /// Mutate the completed set (slice P6 — the driver's transclusion pass
    /// fills each contract record's `PredicateRef` from the callee's facts).
    pub fn set_mut(&mut self) -> &mut OblSet {
        &mut self.set
    }

    /// Consume the context, yielding the completed set.
    pub fn into_set(self) -> OblSet {
        self.set
    }
}

/// Effect names in wire-bit order (constant order, deterministic output).
const EFFECT_NAMES: [(u16, &str); 5] = [
    (EffectSet::SUSPEND, "SUSPEND"),
    (EffectSet::INTERRUPT, "INTERRUPT"),
    (EffectSet::DIVERGE, "DIVERGE"),
    (EffectSet::MMIO, "MMIO"),
    (EffectSet::ALLOC, "ALLOC"),
];

/// The canonical obligation id (Q3): `"<module>::<word>::<kind>::<occurrence>"`.
/// No `alloc::format!` (see [`push_u32_decimal`]).
pub fn canonical_id(module: &str, word: &[u8], kind: Kind, occurrence: u32) -> String {
    let mut out = alloc::string::String::new();
    out.push_str(module);
    out.push_str("::");
    out.push_str(core::str::from_utf8(word).unwrap_or("?"));
    out.push_str("::");
    out.push_str(kind.as_str());
    out.push_str("::");
    push_u32_decimal(&mut out, occurrence);
    out
}

/// The synthesized-per-kind default intent (§Q17, P1.2). One exhaustive
/// label per kind — a new obligation kind without a label is a compile error
/// (same exhaustive-match discipline as `tier.rs`). `subject` is the claim's
/// subject when the caller knows it (a contract predicate name, a subtype
/// name…); the driver enriches it post-extraction where it can.
pub fn default_intent(kind: Kind, subject: &str) -> Intent {
    let label = match kind {
        Kind::SubtypeRange => "value must lie in subtype range",
        Kind::ContractPre => "needs predicate must hold at the call site",
        Kind::ContractPost => "ensures predicate must hold on exit",
        Kind::StackBudget => "data-stack peak must fit the bounded-stack grant",
        Kind::MmioBounds => "MMIO access must stay within the emulated aperture",
    };
    Intent {
        label: label.to_string(),
        subject: subject.to_string(),
        authored: false,
    }
}

/// Compute the cycles (§Q9, P1.2) of a word's block CFG: the nontrivial
/// strongly-connected components (size ≥ 2, or a single block with a
/// self-edge). The block graph is tiny (≤ 16 blocks × ≤ 96 ops), so SCCs are
/// computed as mutual-reachability classes — Tarjan-equivalent, iterative,
/// no recursion, deterministic (cycles ordered by minimum block id; block
/// names `b<id>` ascending).
//
// `needless_range_loop` is allowed deliberately: the Warshall closure below
// is inherently random-access — every iteration reads `reach[i][k]` /
// `reach[k][j]` and writes `reach[i][j]` from the same matrix, so an
// iterator formulation would obscure the algorithm for no gain.
#[allow(clippy::needless_range_loop)]
pub fn compute_cycles(w: &ir::Word) -> Vec<Cycle> {
    // Deduplicated, ascending block ids.
    let mut ids: Vec<u16> = Vec::new();
    for b in w.blocks.iter() {
        if !ids.contains(&b.id.0) {
            ids.push(b.id.0);
        }
    }
    ids.sort_unstable();
    let n = ids.len();
    let index_of = |id: u16| -> Option<usize> {
        for (i, &x) in ids.iter().enumerate() {
            if x == id {
                return Some(i);
            }
        }
        None
    };
    // Directed edges from terminator ops.
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for b in w.blocks.iter() {
        let Some(i) = index_of(b.id.0) else { continue };
        for op in b.ops.iter() {
            match op.kind {
                ir::OpKind::Br { target } => {
                    if let Some(t) = index_of(target.0) {
                        edges.push((i, t));
                    }
                }
                ir::OpKind::BrIf { then_tgt, else_tgt } => {
                    if let Some(t) = index_of(then_tgt.0) {
                        edges.push((i, t));
                    }
                    if let Some(t) = index_of(else_tgt.0) {
                        edges.push((i, t));
                    }
                }
                _ => {}
            }
        }
    }
    // Transitive closure (Warshall) over adjacency.
    let mut reach = vec![vec![false; n]; n];
    for i in 0..n {
        reach[i][i] = true;
    }
    for &(a, b) in &edges {
        reach[a][b] = true;
    }
    for k in 0..n {
        for i in 0..n {
            if reach[i][k] {
                for j in 0..n {
                    reach[i][j] = reach[i][j] || reach[k][j];
                }
            }
        }
    }
    // Mutual-reachability classes; a class is a cycle when it has ≥ 2
    // members or any member has a self-edge (a bounded loop on one block).
    let mut used = vec![false; n];
    let mut classes: Vec<Vec<usize>> = Vec::new();
    for i in 0..n {
        if used[i] {
            continue;
        }
        let mut member: Vec<usize> = Vec::new();
        for j in 0..n {
            if reach[i][j] && reach[j][i] {
                member.push(j);
                used[j] = true;
            }
        }
        member.sort_unstable();
        let self_loop = edges.iter().any(|&(a, b)| a == b && member.contains(&a));
        if member.len() > 1 || self_loop {
            classes.push(member);
        }
    }
    classes.sort_by(|a, b| a[0].cmp(&b[0]));
    let mut out = Vec::with_capacity(classes.len());
    for (idx, member) in classes.iter().enumerate() {
        let mut blocks: Vec<String> = Vec::with_capacity(member.len());
        for &i in member {
            let mut name = String::with_capacity(8);
            name.push('b');
            push_u32_decimal(&mut name, ids[i] as u32);
            blocks.push(name);
        }
        out.push(Cycle {
            index: (idx + 1) as u32,
            blocks,
        });
    }
    out
}

/// FNV-1a 64-bit (the standard parameters; the ABI symbol hash uses the same
/// algorithm in `lmod::hash`, which this crate must not depend on — §5).
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325; // offset basis
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3); // prime
    }
    h
}

/// Lowercase 16-hex-digit encoding of a u64 (the `id_hash` string form).
/// Hand-rolled: `alloc::format!` pulls `alloc::fmt::format_inner` from the
/// toolchain's prebuilt `alloc`, whose unwinding landing pad the hosted
/// `-nodefaultlibs` link cannot resolve.
pub fn format_hex(h: u64) -> String {
    let mut out = String::with_capacity(16);
    push_u64_hex(&mut out, h);
    out
}

/// Append `v` as lowercase hex to `out` (zero → "0"; no leading zeros).
pub fn push_u64_hex(out: &mut String, mut v: u64) {
    let mut buf = [0u8; 16];
    let mut n = 0usize;
    if v == 0 {
        buf[0] = b'0';
        n = 1;
    }
    while v > 0 && n < buf.len() {
        let d = (v & 0xF) as u8;
        buf[n] = match d {
            0..=9 => b'0' + d,
            _ => b'a' + (d - 10),
        };
        n += 1;
        v >>= 4;
    }
    buf[..n].reverse();
    out.push_str(core::str::from_utf8(&buf[..n]).unwrap_or(""));
}

/// Append `v` as decimal to `out` (zero → "0"; no leading zeros).
/// Same hand-rolled rationale as [`push_u64_hex`].
pub fn push_u32_decimal(out: &mut String, mut v: u32) {
    let mut buf = [0u8; 10];
    let mut n = 0usize;
    if v == 0 {
        buf[0] = b'0';
        n = 1;
    }
    while v > 0 && n < buf.len() {
        buf[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
    }
    buf[..n].reverse();
    out.push_str(core::str::from_utf8(&buf[..n]).unwrap_or(""));
}

/// Lossy UTF-8 → String conversion without `alloc::string::String::from_utf8_lossy`.
///
/// The toolchain's prebuilt `alloc` rlib compiles `from_utf8_lossy` with an
/// unwinding landing pad, which the `hosted_rt` `-nodefaultlibs` link of the
/// `#![no_std]` host binaries cannot resolve (`_Unwind_Resume`). This module
/// runs inside exactly those binaries, so the conversion is done by hand over
/// `core::str` (unwinding-free): valid spans are copied, any invalid sequence
/// becomes U+FFFD. Identifiers this converts are ASCII in practice.
pub fn utf8_lossy(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        match core::str::from_utf8(&bytes[i..]) {
            Ok(valid) => {
                out.push_str(valid);
                break;
            }
            Err(e) => {
                let valid_up_to = e.valid_up_to();
                out.push_str(core::str::from_utf8(&bytes[i..i + valid_up_to]).unwrap_or(""));
                match e.error_len() {
                    Some(len) => {
                        out.push('\u{FFFD}');
                        i += valid_up_to + len;
                    }
                    None => {
                        out.push('\u{FFFD}');
                        break;
                    }
                }
            }
        }
    }
    out
}
