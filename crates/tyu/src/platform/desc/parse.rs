//! Descriptor v2 parsing — extends the existing platform.toml reading path.
//!
//! The descriptor is parsed from the *same* `platform.toml` the v1 manifest
//! reader consumes, but as an independent serde model: the v1
//! `PlatformManifest` keeps its fields, and this module reads the v2 sections
//! (`[platform] schema/family`, `[[platform.apertures]]`, `[[platform.devices]]`,
//! `[platform.allocator]`, `[platform.scoped]`, `[platform.metal.trust]`) plus
//! the `[memory]` sections the allocator validation needs.
//!
//! Unknown keys inside the *new* v2 sections are hard parse errors (E3647) —
//! a typo'd `write_knd` must never be silently ignored, because that would
//! change the descriptor's hash and therefore its identity (decision D-5).
//! Unknown *kind names* (aperture/access/write/read/barrier) are E3646 with the
//! supported set listed (decision D-2 registry rule).

use super::{
    full_mask, AccessKind, AllocatorSpec, ApertureKind, BarrierKind, Descriptor, DescriptorError,
    DeviceMap, MemoryModel, MemoryRegionSpec, MmioAperture, ReadKind, RegisterRow, ScopedSpec,
    VerificationSpec, WriteKind, E_DESC_INVALID, E_DESC_UNKNOWN_KIND,
};

/// Parse a platform.toml text into a validated-at-parse descriptor.
///
/// `Ok(None)` when the manifest carries no descriptor v2 content (a legacy
/// pack). `Err` carries a single parse error (E3646/E3647) — the first
/// failure, matching serde's fail-fast contract.
pub fn parse_descriptor(text: &str) -> Result<Option<Descriptor>, DescriptorError> {
    let raw: RawManifest = toml::from_str(text).map_err(descriptor_parse_error)?;
    let Some(platform) = raw.platform else {
        return Ok(None);
    };

    let has_v2 = platform.schema.is_some()
        || !platform.apertures.is_empty()
        || !platform.devices.is_empty()
        || platform.allocator.is_some()
        || platform.scoped.is_some()
        || platform.metal.is_some();
    if !has_v2 {
        return Ok(None);
    }

    let schema = platform.schema.unwrap_or(0);
    if schema == 0 {
        return Err(DescriptorError::new(
            E_DESC_INVALID,
            "missing `[platform] schema` (set schema = 2, or 3 to declare [model])",
        ));
    }
    // P12.1 (§6.7): schema 3 is additive — the descriptor *content* model is
    // unchanged (the `[model]` identity is not board geometry and does not
    // enter the Descriptor/platform_hash; it flows manifest → build →
    // `tyu-compiler --model-semantics`, exactly like the target triple). The
    // recorded `Descriptor.schema` stays the content schema so a pack's
    // board identity never rotates on the additive manifest bump (§13:
    // "load unchanged").
    if schema != super::DESCRIPTOR_SCHEMA && schema != super::MANIFEST_SCHEMA_MODEL {
        return Err(DescriptorError::new(
            E_DESC_INVALID,
            format!(
                "unsupported platform.toml schema {} (this toolchain supports {} and {})",
                schema,
                super::DESCRIPTOR_SCHEMA,
                super::MANIFEST_SCHEMA_MODEL
            ),
        ));
    }
    if raw.model.is_some() && schema < super::MANIFEST_SCHEMA_MODEL {
        return Err(DescriptorError::new(
            E_DESC_INVALID,
            format!(
                "platform.toml declares [model] but schema = {} (set schema = {})",
                schema,
                super::MANIFEST_SCHEMA_MODEL
            ),
        ));
    }
    if let Some(model) = &raw.model {
        validate_model_section(model)?;
    }

    let apertures = platform
        .apertures
        .iter()
        .map(|w| {
            Ok(MmioAperture {
                id: w.id,
                name: w.name.clone(),
                kind: parse_aperture_kind(&w.kind)?,
                base: w.base,
                size: w.size,
                reloc_isa: w.bind.as_deref().map(parse_reloc_isa).transpose()?,
                scratch: w.scratch,
            })
        })
        .collect::<Result<Vec<_>, DescriptorError>>()?;

    let devices = platform
        .devices
        .iter()
        .map(|d| {
            let registers = d
                .registers
                .iter()
                .map(parse_register)
                .collect::<Result<Vec<_>, DescriptorError>>()?;
            Ok(DeviceMap {
                map: d.map.clone(),
                instance: d.instance.clone(),
                aperture: d.aperture,
                base_offset: d.base_offset,
                registers,
            })
        })
        .collect::<Result<Vec<_>, DescriptorError>>()?;

    let allocator = platform.allocator.as_ref().map(|a| AllocatorSpec {
        region: a.region.clone(),
        offset: a.offset,
        length: a.length,
        impl_path: a.r#impl.clone().unwrap_or_default(),
        policy: a.policy.clone().unwrap_or_default(),
    });

    let scoped = platform.scoped.as_ref().map(|s| ScopedSpec {
        metadata_slots_max: s.metadata_slots_max,
    });

    let metal_trust = platform
        .metal
        .as_ref()
        .and_then(|m| m.trust.as_ref())
        .map(|t| t.words.clone())
        .unwrap_or_default();

    let verification = match &raw.verification {
        None => VerificationSpec::default(),
        Some(v) => {
            // Amended §6.4: `data_stack_slots` was removed — N_main is
            // derived from the runtime binary's geometry, never hand-declared
            // (stack-bound-analysis.md §13). Acknowledge the key to fail loud
            // with a migration message instead of a generic unknown-field
            // error.
            if v.data_stack_slots.is_some() {
                return Err(DescriptorError::new(
                    super::E_DESC_VERIFICATION_INVALID,
                    String::from(
                        "[verification] data_stack_slots was removed (static-verification.md \
                         §6.4 amendment): N_main is derived from the runtime binary's \
                         data-stack geometry (__lang_ds_limit − __lang_ds_base); delete the \
                         key from the pack",
                    ),
                ));
            }
            VerificationSpec {
                isr_stack_slots: v
                    .isr_stack_slots
                    .unwrap_or(codegen_core::compiled_desc::DEFAULT_ISR_STACK_SLOTS),
            }
        }
    };

    Ok(Some(Descriptor {
        // The descriptor *content* schema (see the gate above): the manifest
        // schema stamp may be 2 or 3, but the content model compiled from it
        // is v2 in both — recording the stamp here would rotate the canonical
        // form (and platform_hash) on an additive manifest bump.
        schema: super::DESCRIPTOR_SCHEMA,
        name: platform.name,
        family: platform.family.unwrap_or_default(),
        description: platform.description,
        apertures,
        devices,
        allocator,
        scoped,
        metal_trust,
        memory: memory_model(&raw.memory),
        verification,
    }))
}

fn parse_register(r: &RawRegister) -> Result<RegisterRow, DescriptorError> {
    let write_kind = parse_write_kind(r.write_kind.as_deref().unwrap_or("plain"))?;
    let read_kind = parse_read_kind(r.read_kind.as_deref().unwrap_or("plain"))?;
    let barrier = parse_barrier(r.barrier.as_deref().unwrap_or("none"))?;
    let access = parse_access(&r.access)?;
    Ok(RegisterRow {
        offset: r.offset,
        name: r.name.clone(),
        width: r.width,
        access,
        write_kind,
        read_kind,
        atomic_max: r.atomic_max.unwrap_or(r.width),
        mask: r.mask.unwrap_or_else(|| full_mask(r.width)),
        reset: r.reset.unwrap_or(0),
        barrier,
        interrupt: r.interrupt,
        irq: r.irq,
    })
}

fn memory_model(raw: &Option<RawMemory>) -> MemoryModel {
    let mut regions = Vec::new();
    let Some(memory) = raw else {
        return MemoryModel { regions };
    };
    let ds_region = memory.ds_region.as_deref();
    let ds_size = memory.ds_size;
    for region in [&memory.flash, &memory.sram].into_iter().flatten() {
        let this_ds_size = if ds_region == Some(region.name.as_str()) {
            ds_size
        } else {
            None
        };
        regions.push(MemoryRegionSpec {
            name: region.name.clone(),
            origin: region.origin,
            length: region.length,
            ds_size: this_ds_size,
        });
    }
    MemoryModel { regions }
}

// ---------------------------------------------------------------------------
// Kind-name mapping (decision D-2: compiler-owned, registry-validated names).
// ---------------------------------------------------------------------------

fn parse_reloc_isa(s: &str) -> Result<codegen_core::RelocIsa, DescriptorError> {
    match s {
        "arm-thumb-ldr-literal" => Ok(codegen_core::RelocIsa::ArmThumbLdrLiteral),
        "riscv-hi20-lo12" => Ok(codegen_core::RelocIsa::RiscVHi20Lo12),
        other => Err(DescriptorError::new(
            E_DESC_INVALID,
            format!(
                "unknown aperture bind '{other}' (supported: arm-thumb-ldr-literal, riscv-hi20-lo12)"
            ),
        )),
    }
}

fn parse_aperture_kind(s: &str) -> Result<ApertureKind, DescriptorError> {
    match s {
        "bus" => Ok(ApertureKind::Bus),
        "emulated" => Ok(ApertureKind::Emulated),
        other => Err(unknown_kind("aperture kind", other, &["bus", "emulated"])),
    }
}

fn parse_access(s: &str) -> Result<AccessKind, DescriptorError> {
    match s {
        "ro" => Ok(AccessKind::Ro),
        "wo" => Ok(AccessKind::Wo),
        "rw" => Ok(AccessKind::Rw),
        other => Err(unknown_kind("register access", other, &["ro", "wo", "rw"])),
    }
}

fn parse_write_kind(s: &str) -> Result<WriteKind, DescriptorError> {
    match s {
        "plain" => Ok(WriteKind::Plain),
        "w1s" => Ok(WriteKind::W1s),
        "w1c" => Ok(WriteKind::W1c),
        "xor" => Ok(WriteKind::Xor),
        other => Err(unknown_kind(
            "write kind",
            other,
            &["plain", "w1s", "w1c", "xor"],
        )),
    }
}

fn parse_read_kind(s: &str) -> Result<ReadKind, DescriptorError> {
    match s {
        "plain" => Ok(ReadKind::Plain),
        "effectful" => Ok(ReadKind::Effectful),
        other => Err(unknown_kind("read kind", other, &["plain", "effectful"])),
    }
}

fn parse_barrier(s: &str) -> Result<BarrierKind, DescriptorError> {
    match s {
        "none" => Ok(BarrierKind::None),
        "before" => Ok(BarrierKind::Before),
        "after" => Ok(BarrierKind::After),
        "both" => Ok(BarrierKind::Both),
        other => Err(unknown_kind(
            "barrier",
            other,
            &["none", "before", "after", "both"],
        )),
    }
}

fn unknown_kind(kind: &str, found: &str, supported: &[&str]) -> DescriptorError {
    DescriptorError::new(
        E_DESC_UNKNOWN_KIND,
        format!(
            "unknown {kind} '{found}' (supported: {})",
            supported.join("|")
        ),
    )
}

fn descriptor_parse_error(e: toml::de::Error) -> DescriptorError {
    let span = e
        .span()
        .map(|r| format!(" at byte {}..{}", r.start, r.end))
        .unwrap_or_default();
    DescriptorError::new(E_DESC_INVALID, format!("descriptor parse error{span}: {e}"))
}

// ---------------------------------------------------------------------------
// Raw serde shapes. `deny_unknown_fields` on every *new* v2 section: a typo
// in a new key must be a hard error, never a silent hash-affecting omission.
// ---------------------------------------------------------------------------

#[derive(serde::Deserialize)]
struct RawManifest {
    #[serde(default)]
    platform: Option<RawPlatformSection>,
    #[serde(default)]
    memory: Option<RawMemory>,
    /// `[verification]` (static-verification.md §6.4, amended) — optional
    /// ISR grant; absence keeps the default (`N_isr` 32). `N_main` is derived
    /// from the runtime binary's geometry, never declared.
    #[serde(default)]
    verification: Option<RawVerification>,
    /// `[model]` (developer-proof-pipeline.md §6.7, P12.1) — acknowledged and
    /// validated here so a typo'd key fails loud (E3646/E3647) at
    /// descriptor-compile time, exactly like the other new sections. The
    /// parsed values are *not* carried into the `Descriptor`: the model id is
    /// build identity, not board geometry, and travels to tyu-compiler via the
    /// manifest → `tyu build` → `--model-semantics` path.
    #[serde(default)]
    model: Option<RawModel>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawModel {
    model_semantics: String,
    #[serde(default)]
    mmio: Option<String>,
    #[serde(default)]
    concurrency: Option<String>,
}

/// Closed-set validation of `[model]` (§6.7): the id must be non-empty, and
/// `mmio`/`concurrency` must come from their v1 value sets. Unknown values
/// are E3646 with the supported set named (the D-2 registry rule).
fn validate_model_section(model: &RawModel) -> Result<(), DescriptorError> {
    if model.model_semantics.is_empty() {
        return Err(DescriptorError::new(
            E_DESC_INVALID,
            "[model] model_semantics must be a non-empty id (\"tyu.model/<bundle>/<ver>\" or \"unmodeled\")",
        ));
    }
    if let Some(mmio) = &model.mmio {
        if !super::super::config::ModelSection::MMIO_VALUES.contains(&mmio.as_str()) {
            return Err(DescriptorError::new(
                E_DESC_UNKNOWN_KIND,
                format!(
                    "unknown [model] mmio '{}' (supported: {})",
                    mmio,
                    super::super::config::ModelSection::MMIO_VALUES.join("|")
                ),
            ));
        }
    }
    if let Some(concurrency) = &model.concurrency {
        if !super::super::config::ModelSection::CONCURRENCY_VALUES.contains(&concurrency.as_str()) {
            return Err(DescriptorError::new(
                E_DESC_UNKNOWN_KIND,
                format!(
                    "unknown [model] concurrency '{}' (supported: {})",
                    concurrency,
                    super::super::config::ModelSection::CONCURRENCY_VALUES.join("|")
                ),
            ));
        }
    }
    Ok(())
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVerification {
    /// Acknowledged only to fail loud with a migration message: the key was
    /// removed by the amended §6.4 (N_main is derived, never hand-declared).
    #[serde(default)]
    data_stack_slots: Option<u32>,
    #[serde(default)]
    isr_stack_slots: Option<u32>,
}

// v1 fields (`compiler_interface`, `isa`) are acknowledged so
// deny_unknown_fields does not reject them; they are never read by the
// descriptor. `RawRegion.exec` is likewise v1-only.
#[allow(dead_code)]
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlatformSection {
    name: String,
    /// v1 runtime-kind declaration (`hosted` | `metal`) — acknowledged so
    /// deny_unknown_fields does not reject it; the descriptor flow itself is
    /// kind-neutral (the build owns the hosted/metal split).
    #[allow(dead_code)]
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    schema: Option<u32>,
    #[serde(default)]
    family: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, rename = "compiler-interface")]
    compiler_interface: Option<u16>,
    /// v1 ISA rows — acknowledged so deny_unknown_fields does not reject them.
    #[serde(default)]
    isa: Vec<toml::Value>,
    #[serde(default)]
    apertures: Vec<RawAperture>,
    #[serde(default)]
    devices: Vec<RawDevice>,
    #[serde(default)]
    allocator: Option<RawAllocator>,
    #[serde(default)]
    scoped: Option<RawScoped>,
    #[serde(default)]
    metal: Option<RawPlatformMetal>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAperture {
    id: u16,
    name: String,
    kind: String,
    #[serde(default)]
    base: Option<u64>,
    size: u32,
    /// Optional `bind = "arm-thumb-ldr-literal" | "riscv-hi20-lo12"` (P6).
    #[serde(default)]
    bind: Option<String>,
    /// Declared test scratch: aperture may alias a `[memory]` region (D-14).
    #[serde(default)]
    scratch: bool,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDevice {
    map: String,
    instance: String,
    aperture: u16,
    base_offset: u32,
    #[serde(default)]
    registers: Vec<RawRegister>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRegister {
    offset: u32,
    name: String,
    width: u8,
    access: String,
    #[serde(default)]
    write_kind: Option<String>,
    #[serde(default)]
    read_kind: Option<String>,
    #[serde(default)]
    atomic_max: Option<u8>,
    #[serde(default)]
    mask: Option<u64>,
    #[serde(default)]
    reset: Option<u64>,
    #[serde(default)]
    barrier: Option<String>,
    /// Datasheet NVIC IRQ number for an `@interrupt` binding (P8).
    #[serde(default)]
    interrupt: Option<u16>,
    /// Datasheet interrupt request number (P8).
    #[serde(default)]
    irq: Option<u16>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAllocator {
    region: String,
    offset: u64,
    length: u64,
    #[serde(default)]
    r#impl: Option<String>,
    #[serde(default)]
    policy: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawScoped {
    metadata_slots_max: u32,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlatformMetal {
    #[serde(default)]
    trust: Option<RawMetalTrust>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMetalTrust {
    #[serde(default)]
    words: Vec<String>,
}

#[derive(serde::Deserialize)]
struct RawMemory {
    #[serde(default)]
    flash: Option<RawRegion>,
    #[serde(default)]
    sram: Option<RawRegion>,
    #[serde(default)]
    ds_region: Option<String>,
    #[serde(default)]
    ds_size: Option<u64>,
}

#[allow(dead_code)]
#[derive(serde::Deserialize)]
struct RawRegion {
    name: String,
    origin: u64,
    length: u64,
    #[serde(default)]
    exec: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_ok(text: &str) -> Descriptor {
        parse_descriptor(text).unwrap().expect("descriptor present")
    }

    #[test]
    fn legacy_manifest_has_no_descriptor() {
        let text = r#"
[platform]
name = "demo"
compiler-interface = 1
description = "demo pack"

[[platform.isa]]
triple = "x86_64-unknown-none"
arch = "x86_64"
default = true
"#;
        assert!(parse_descriptor(text).unwrap().is_none());
    }

    #[test]
    fn schema_two_with_empty_tables_parses() {
        let text = r#"
[platform]
name = "demo"
schema = 2
family = "demo"
"#;
        let desc = parse_ok(text);
        assert_eq!(desc.schema, 2);
        assert_eq!(desc.name, "demo");
        assert_eq!(desc.family, "demo");
        assert!(desc.apertures.is_empty());
        assert!(desc.devices.is_empty());
        assert!(desc.allocator.is_none());
        assert!(desc.metal_trust.is_empty());
    }

    #[test]
    fn defaults_resolve_explicit_and_omitted_identically() {
        let explicit = r#"
[platform]
name = "demo"
schema = 2
family = "demo"

[[platform.apertures]]
id = 0
name = "mmio"
kind = "bus"
base = 0x20000000
size = 0x1000

[[platform.devices]]
map = "Scratch"
instance = "scratch"
aperture = 0
base_offset = 0x0
registers = [
  { offset = 0x0, name = "A", width = 32, access = "rw", write_kind = "plain", read_kind = "plain", atomic_max = 32 },
]
"#;
        let omitted = r#"
[platform]
name = "demo"
schema = 2
family = "demo"
[[platform.apertures]]
id = 0
name = "mmio"
kind = "bus"
size = 0x1000
[[platform.devices]]
map = "Scratch"
instance = "scratch"
aperture = 0
base_offset = 0
registers = [
  { offset = 0x0, name = "A", width = 32, access = "rw" },
]
"#;
        let a = parse_ok(explicit);
        let b = parse_ok(omitted);
        let reg_a = &a.devices[0].registers[0];
        let reg_b = &b.devices[0].registers[0];
        assert_eq!(
            reg_a, reg_b,
            "explicit defaults must equal omitted defaults"
        );
        assert_eq!(reg_a.write_kind, WriteKind::Plain);
        assert_eq!(reg_a.atomic_max, 32);
        assert_eq!(reg_a.mask, 0xffff_ffff);
        assert_eq!(reg_a.reset, 0);
        assert_eq!(reg_a.barrier, BarrierKind::None);
    }

    #[test]
    fn unknown_write_kind_is_e3646_with_supported_set() {
        let text = r#"
[platform]
name = "demo"
schema = 2
[[platform.devices]]
map = "G"
instance = "g"
aperture = 0
base_offset = 0
registers = [
  { offset = 0x0, name = "r", width = 32, access = "rw", write_kind = "w1x" },
]
"#;
        let err = parse_descriptor(text).unwrap_err();
        assert_eq!(err.code, E_DESC_UNKNOWN_KIND);
        assert!(err.detail.contains("write kind"), "{}", err.detail);
        assert!(err.detail.contains("plain|w1s|w1c"), "{}", err.detail);
    }

    #[test]
    fn unknown_key_in_new_section_is_e3647() {
        let text = r#"
[platform]
name = "demo"
schema = 2
[[platform.apertures]]
id = 0
name = "mmio"
kind = "bus"
size = 0x1000
siz = 0x2000
"#;
        let err = parse_descriptor(text).unwrap_err();
        assert_eq!(err.code, E_DESC_INVALID);
        assert!(err.detail.contains("unknown field"), "{}", err.detail);
    }

    #[test]
    fn missing_schema_is_e3647() {
        let text = r#"
[platform]
name = "demo"
[[platform.apertures]]
id = 0
name = "mmio"
kind = "bus"
size = 0x1000
"#;
        let err = parse_descriptor(text).unwrap_err();
        assert_eq!(err.code, E_DESC_INVALID);
        assert!(err.detail.contains("schema"), "{}", err.detail);
    }

    #[test]
    fn unsupported_schema_is_e3647() {
        let text = r#"
[platform]
name = "demo"
schema = 1
"#;
        let err = parse_descriptor(text).unwrap_err();
        assert_eq!(err.code, E_DESC_INVALID);
        assert!(err.detail.contains("schema 1"), "{}", err.detail);
    }

    #[test]
    fn memory_model_flags_ds_region() {
        let text = r#"
[platform]
name = "demo"
schema = 2
[memory]
flash = { name = "FLASH", origin = 0x10000000, length = 0x400000 }
sram = { name = "SRAM", origin = 0x20000000, length = 0x84000 }
ds_region = "SRAM"
ds_size = 0x4000
"#;
        let desc = parse_ok(text);
        assert_eq!(desc.memory.regions.len(), 2);
        let sram = desc.region("SRAM").unwrap();
        assert_eq!(sram.ds_size, Some(0x4000));
        assert_eq!(desc.region("FLASH").unwrap().ds_size, None);
    }

    // --- P12.1: [model] section (developer-proof-pipeline.md §6.7) ---

    #[test]
    fn schema_three_with_model_parses_content_schema_stays_two() {
        let text = r#"
[platform]
name = "demo"
schema = 3
family = "demo"

[model]
model_semantics = "tyu.model/demo/1"
mmio = "nondeterministic"
concurrency = "abstract-atomic"
"#;
        let desc = parse_ok(text);
        // The manifest stamp is 3, but the descriptor *content* model is v2
        // in both — the board identity never rotates on the additive bump.
        assert_eq!(desc.schema, 2);
    }

    #[test]
    fn schema_three_without_model_parses() {
        let text = r#"
[platform]
name = "demo"
schema = 3
"#;
        let desc = parse_ok(text);
        assert_eq!(desc.schema, 2);
    }

    #[test]
    fn model_under_schema_two_is_e3647() {
        let text = r#"
[platform]
name = "demo"
schema = 2

[model]
model_semantics = "tyu.model/demo/1"
"#;
        let err = parse_descriptor(text).unwrap_err();
        assert_eq!(err.code, E_DESC_INVALID);
        assert!(err.detail.contains("[model]"), "{}", err.detail);
        assert!(err.detail.contains("schema = 3"), "{}", err.detail);
    }

    #[test]
    fn unknown_model_mmio_value_is_e3646() {
        let text = r#"
[platform]
name = "demo"
schema = 3

[model]
model_semantics = "tyu.model/demo/1"
mmio = "strong"
"#;
        let err = parse_descriptor(text).unwrap_err();
        assert_eq!(err.code, E_DESC_UNKNOWN_KIND);
        assert!(err.detail.contains("mmio"), "{}", err.detail);
        assert!(err.detail.contains("nondeterministic"), "{}", err.detail);
    }

    #[test]
    fn unknown_model_concurrency_value_is_e3646() {
        let text = r#"
[platform]
name = "demo"
schema = 3

[model]
model_semantics = "unmodeled"
concurrency = "preemptive"
"#;
        let err = parse_descriptor(text).unwrap_err();
        assert_eq!(err.code, E_DESC_UNKNOWN_KIND);
        assert!(err.detail.contains("concurrency"), "{}", err.detail);
    }

    #[test]
    fn unknown_key_in_model_section_is_e3647() {
        let text = r#"
[platform]
name = "demo"
schema = 3

[model]
model_semantics = "unmodeled"
refined = true
"#;
        let err = parse_descriptor(text).unwrap_err();
        assert_eq!(err.code, E_DESC_INVALID);
        assert!(err.detail.contains("unknown field"), "{}", err.detail);
    }

    /// P12 finding 5 (§13 forward rejection): a schema-4 stamp is a FUTURE
    /// manifest the current toolchain must refuse to consume — never a
    /// silent parse. The error names both supported stamps.
    #[test]
    fn schema_four_is_forward_rejected() {
        let text = r#"
[platform]
name = "demo"
schema = 4
"#;
        let err = parse_descriptor(text).unwrap_err();
        assert_eq!(err.code, E_DESC_INVALID);
        assert!(err.detail.contains("schema 4"), "{}", err.detail);
        assert!(err.detail.contains("2"), "{}", err.detail);
        assert!(err.detail.contains("3"), "{}", err.detail);
    }
}
