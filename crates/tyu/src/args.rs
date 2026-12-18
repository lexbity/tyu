//! Minimal argument parser for the `tyu` toolchain driver.

use std::path::PathBuf;
use std::time::Duration;

use codegen_core::{FeatureSet, Target};

use crate::platform;

/// Top-level subcommands.
#[derive(Debug)]
pub enum Command {
    Build(BuildArgs),
    Run(RunArgs),
    Test(TestArgs),
    Deploy(DeployArgs),
    Platform(PlatformArgs),
    ToolchainCheck(ToolchainCheckArgs),
    Proof(ProofArgs),
    Cert(CertArgs),
    Doctor(DoctorArgs),
    Clean,
    /// Help was explicitly requested (`--help`/`-h`); exit 0.
    Help,
    /// Argument parsing failed (unknown flag/command, bad value); the error
    /// has already been printed to stderr. Dispatched to a non-zero exit so
    /// scripted invocations don't silently "pass" on a typo'd flag.
    Usage,
}

/// Arguments for the `proof` subcommand (PLAN-VERIFY-3 P6).
#[derive(Debug)]
pub enum ProofArgs {
    /// `tyu proof init [--dir=<dir>] [input.mod]` — scaffold the
    /// developer-owned `proofs/` directory (root import, per-module
    /// templates, README, `.gitignore`); idempotent.
    Init {
        /// Project root (default: the `tyu.toml` location or CWD).
        dir: Option<PathBuf>,
        /// An entry `.mod` file whose module graph the templates enumerate.
        input: Option<PathBuf>,
    },
    /// `tyu proof fill [--dir=<root>] [input.mod]` (P10.2) — write
    /// unreviewed candidate theorem files to `proofs/candidates/` (the
    /// port's `fill` exe over the project's extracted obligation artifacts);
    /// never touches developer-authored files.
    Fill {
        /// Project root (default: the `tyu.toml` location or CWD).
        dir: Option<PathBuf>,
        /// An entry `.mod` file whose artifacts are filled (used when no
        /// `.tyu-oblig` extraction exists yet).
        input: Option<PathBuf>,
        /// P10.2: per-obligation automation budget in seconds (default 10;
        /// recorded in the candidates and honored by the measurement).
        fill_budget: Option<u32>,
        /// The target the standalone extraction compiles for (default
        /// `x86_64-unknown-none`; a prior build's artifacts carry their own).
        target: codegen_core::Target,
    },
}

/// Arguments for the `cert` subcommand (PLAN-VERIFY-3 P11.3, FR-9): host-side
/// verification/inspection of `<image>.tyucert/` certification packages.
#[derive(Debug)]
pub enum CertArgs {
    /// `tyu cert verify [--image=<path>] [--key-sign=<keyref>] <pkg>`
    /// — B4 → B1 → B2 → B3, fail-fast (E6503 on any mismatch). The image
    /// defaults to the sibling of the package (`<image>.tyucert` →
    /// `<image>`); `--key-sign` additionally verifies `package.sig`.
    Verify {
        /// The certification package dir (`<image>.tyucert/`).
        pkg: PathBuf,
        /// The image to bind B1/B2 against (default: the sibling path).
        image: Option<PathBuf>,
        /// A keyref for `package.sig` HMAC verification (B4).
        key_sign: Option<String>,
    },
    /// `tyu cert show <pkg>` — render per-module trust counts, claims, the
    /// candidate ratio, the certifier identity, and the shipped TCB boundary.
    Show { pkg: PathBuf },
    /// `tyu cert diff <pkg-a> <pkg-b>` — structural comparison.
    Diff { a: PathBuf, b: PathBuf },
}

/// The developer-proof tool requested via `--verify-tool=<tool>`
/// (PLAN-VERIFY-3 P6.2, FR-3). Closed set: `lean` is the one recognized port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyTool {
    /// The Lean 4 verification port (`verification/ports/lean`): generated
    /// statements, `lake build`, and (from P7) the harvest exe.
    Lean,
}

impl VerifyTool {
    pub fn parse(v: &str) -> Option<Self> {
        match v {
            "lean" => Some(VerifyTool::Lean),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            VerifyTool::Lean => "lean",
        }
    }
}

/// Arguments for the `platform` subcommand.
#[derive(Debug)]
pub enum PlatformArgs {
    List,
    Info { name: String, isa: Option<String> },
    Lint { name: String, all: bool },
    New { name: String },
}

/// Arguments for the `toolchain check` subcommand.
#[derive(Debug)]
pub struct ToolchainCheckArgs {
    pub target: String,
}

/// Selected `tyu doctor` tier (FR-11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoctorTier {
    Hosted,
    Metal,
    Proof,
    All,
}

impl DoctorTier {
    pub fn name(self) -> &'static str {
        match self {
            DoctorTier::Hosted => "hosted",
            DoctorTier::Metal => "metal",
            DoctorTier::Proof => "proof",
            DoctorTier::All => "all",
        }
    }

    /// Metal-tier tool-role checks (D04–D08) run for metal and all.
    pub fn includes_metal(self) -> bool {
        matches!(self, DoctorTier::Metal | DoctorTier::All)
    }

    /// Proof-tier tools (elan/lean, D10) run for proof and all.
    pub fn includes_proof(self) -> bool {
        matches!(self, DoctorTier::Proof | DoctorTier::All)
    }
}

/// Output format for `tyu doctor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoctorFormat {
    Human,
    Json,
}

/// Arguments for the `tyu doctor` subcommand (PLAN-RELEASE-1 S7/S8).
#[derive(Debug)]
pub struct DoctorArgs {
    pub tier: DoctorTier,
    pub format: DoctorFormat,
    /// `--platform=<triple>` restricts the metal roles (D04–D09) to one target.
    pub platform: Option<codegen_core::Target>,
    pub json_out: Option<String>,
    /// `--fix` (FR-16): auto-executes the elan bootstrap ONLY; every other
    /// fix is printed as the platform-appropriate command.
    pub fix: bool,
}

/// Encryption mode for deploy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EncryptMode {
    None,
    Fleet,
    Device,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum BuildMode {
    Static,
    Dynamic,
}

impl BuildMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "static" => Some(Self::Static),
            "dynamic" => Some(Self::Dynamic),
            _ => None,
        }
    }
}

/// The deploy-time verify-policy requirement (P11.3, §Q7 rule 3 / FR-8):
/// the deployed module's `verify_manifest` must satisfy it (E6510).
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub enum DeployVerifyPolicy {
    /// No requirement — modules with or without a manifest deploy.
    #[default]
    OpenOk,
    /// The module must carry a manifest declaring at least `no-open`.
    NoOpen,
    /// `proven` — the module must declare `proven` and a modeled bundle.
    Proven,
}

impl DeployVerifyPolicy {
    /// The byte-level requirement encoding the loader's `VerifyPolicy` and
    /// `lmod::verify_manifest::satisfies` share (0 Off / 1 RequireNoOpen /
    /// 2 RequireProven) — the one mapping every enforcer (loader hook,
    /// deploy gate, pairing walk) uses, so they cannot drift.
    pub fn requirement(self) -> u8 {
        match self {
            DeployVerifyPolicy::OpenOk => 0,
            DeployVerifyPolicy::NoOpen => 1,
            DeployVerifyPolicy::Proven => 2,
        }
    }
}

/// Arguments for the `deploy` subcommand.
#[derive(Debug)]
pub struct DeployArgs {
    pub target: Target,
    pub platform: Option<String>,
    pub isa: Option<String>,
    pub input: PathBuf,
    pub include_dirs: Vec<PathBuf>,
    pub sysroot: Option<PathBuf>,
    pub out_dir: PathBuf,
    pub enc_mode: EncryptMode,
    pub key_encrypt: Option<String>,
    pub key_sign: Option<String>,
    pub sign: bool,
    pub commit_otp: bool,
    pub device_keys_dir: Option<PathBuf>,
    pub profile: Option<String>,
    pub feature_set: FeatureSet,
    pub verify_policy: DeployVerifyPolicy,
    /// A `tyu.vm/1` summary the deployed module's verify_manifest is
    /// assembled from at pack time (P11.3; the build emits it when its
    /// verdict set satisfies the policy).
    pub verify_manifest: Option<PathBuf>,
    /// P10.2 (§Q10): `--proven-no-candidates` — a proven-required deploy must
    /// fail when any discharged certificate is candidate-authored (default:
    /// candidates admissible — kernel-checked; refusing them is process
    /// preference).
    pub proven_no_candidates: bool,
}

impl DeployArgs {
    /// The build-side policy corresponding to the deploy's requirement (so
    /// `tyu deploy --verify-policy=proven` builds under `proven` and the
    /// derived `tyu.vm/1` summaries + root manifest carry that policy — the
    /// automatic manifest path, P11.1).
    fn build_policy(&self) -> VerifyPolicy {
        match self.verify_policy {
            DeployVerifyPolicy::OpenOk => VerifyPolicy::OpenOk,
            DeployVerifyPolicy::NoOpen => VerifyPolicy::NoOpen,
            DeployVerifyPolicy::Proven => VerifyPolicy::Proven,
        }
    }

    pub fn to_build_args(&self) -> BuildArgs {
        BuildArgs {
            target: self.target,
            platform: self.platform.clone(),
            isa: self.isa.clone(),
            input: self.input.clone(),
            include_dirs: self.include_dirs.clone(),
            sysroot: self.sysroot.clone(),
            out_dir: self.out_dir.clone(),
            profile: self.profile.clone(),
            feature_set: self.feature_set,
            mode: None,
            metal_sign_key: None,
            metal_kek: None,
            metal_encrypt_mode: None,
            verbose: false,
            verify: VerifyMode::On,
            proven_no_candidates: self.proven_no_candidates,
            verify_policy: self.build_policy(),
            verify_manifest: self.verify_manifest.clone(),
            elide_stack_guards: false,
            verify_tool: None,
        }
    }
}

/// Arguments for the `build` subcommand.
#[derive(Debug)]
pub struct BuildArgs {
    pub target: Target,
    pub platform: Option<String>,
    pub isa: Option<String>,
    pub input: PathBuf,
    pub include_dirs: Vec<PathBuf>,
    pub sysroot: Option<PathBuf>,
    pub out_dir: PathBuf,
    /// Profile name from `--profile=<name>`, resolved to `feature_set` in main.rs.
    pub profile: Option<String>,
    /// Resolved feature set (set by main.rs after profile resolution).
    pub feature_set: FeatureSet,
    pub mode: Option<BuildMode>,
    pub metal_sign_key: Option<String>,
    pub metal_kek: Option<String>,
    pub metal_encrypt_mode: Option<EncryptMode>,
    /// `-v`/`--verbose`: report per-module platform_hash + aperture table.
    pub verbose: bool,
    /// P4: verdict-driven emission (default On; Off = FR-22 legacy path).
    pub verify: VerifyMode,
    /// P4: policy on open/assumed obligations (default open-ok).
    pub verify_policy: VerifyPolicy,
    /// P11: a `tyu.vm/1` summary assembled into the packed module's
    /// `verify_manifest` record (verdict provenance travels in the image).
    pub verify_manifest: Option<PathBuf>,
    /// Slice P7 (Q5/FR-11): `--elide-stack-guards` — two-pass elision of the
    /// x86_64 data-stack overflow guards. tyu sets `--elide-ds-guards` on
    /// tyu-compiler only when its extraction pass + image composition prove the
    /// image-level `stack-budget(main)` obligation discharged.
    pub elide_stack_guards: bool,
    /// P6.2 (FR-3): `--verify-tool=lean` — run the developer-proof pipeline
    /// (generated statements, lake package, harvest). `None` = the classic
    /// in-tree verification pipeline only.
    pub verify_tool: Option<VerifyTool>,
    /// P10.2 (§Q10): `--proven-no-candidates` — under `--verify-policy=
    /// proven`, fail the build when any discharged certificate is
    /// candidate-authored (a fleet operator MAY set this; default: candidates
    /// are admissible — they are kernel-checked; refusing them is process
    /// preference, not soundness).
    pub proven_no_candidates: bool,
}

/// Arguments for the `run` subcommand.
#[derive(Debug)]
pub struct RunArgs {
    pub target: Target,
    pub platform: Option<String>,
    pub isa: Option<String>,
    pub input: PathBuf,
    pub include_dirs: Vec<PathBuf>,
    pub sysroot: Option<PathBuf>,
    pub out_dir: PathBuf,
    pub profile: Option<String>,
    pub feature_set: FeatureSet,
    pub timeout: Duration,
    pub runner_override: Option<String>,
    pub mode: Option<BuildMode>,
    pub metal_sign_key: Option<String>,
    pub metal_kek: Option<String>,
    pub metal_encrypt_mode: Option<EncryptMode>,
    pub verbose: bool,
    /// P4: verdict-driven emission (default On; Off = FR-22 legacy path).
    pub verify: VerifyMode,
    /// P4: policy on open/assumed obligations (default open-ok).
    pub verify_policy: VerifyPolicy,
    /// P11: a `tyu.vm/1` summary assembled into the packed module's
    /// `verify_manifest` record at build time.
    pub verify_manifest: Option<PathBuf>,
    /// Slice P7: image-level data-stack guard elision (two-pass).
    pub elide_stack_guards: bool,
    /// P6.2 (FR-3): `--verify-tool=lean` — run the developer-proof pipeline.
    pub verify_tool: Option<VerifyTool>,
    /// P10.2: `--proven-no-candidates` (see [`BuildArgs`]).
    pub proven_no_candidates: bool,
}

impl RunArgs {
    pub fn to_build_args(&self) -> BuildArgs {
        BuildArgs {
            target: self.target,
            platform: self.platform.clone(),
            isa: self.isa.clone(),
            input: self.input.clone(),
            include_dirs: self.include_dirs.clone(),
            sysroot: self.sysroot.clone(),
            out_dir: self.out_dir.clone(),
            profile: self.profile.clone(),
            feature_set: self.feature_set,
            mode: self.mode,
            metal_sign_key: self.metal_sign_key.clone(),
            metal_kek: self.metal_kek.clone(),
            metal_encrypt_mode: self.metal_encrypt_mode,
            verbose: false,
            verify: self.verify,
            proven_no_candidates: self.proven_no_candidates,
            verify_policy: self.verify_policy,
            verify_manifest: self.verify_manifest.clone(),
            elide_stack_guards: self.elide_stack_guards,
            verify_tool: self.verify_tool,
        }
    }
}

/// Arguments for the `test` subcommand.
#[derive(Debug)]
pub struct TestArgs {
    pub target: Target,
    pub platform: Option<String>,
    pub isa: Option<String>,
    pub all_targets: bool,
    pub all_platforms: bool,
    pub filter: Option<String>,
    pub manifest_path: PathBuf,
    pub profile: Option<String>,
    pub feature_set: FeatureSet,
    pub qualify: bool,
    pub format: ReportFormat,
    pub report_out: Option<PathBuf>,
    /// Link/load mode for built fixture images. `None`/`Static` uses the
    /// fixture+runner static-link path; `Dynamic` is gated (see `test_cmd::run`).
    pub mode: Option<BuildMode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFormat {
    Human,
    Json,
}

/// Slice P4 (static-verification.md §10/§7.4): whether `tyu build` runs the
/// verification pipeline — `--checks=undischarged --verdicts=…` to tyu-compiler with
/// per-module verdict caching — or reproduces the pre-P4 build exactly
/// (`--verify=off`, FR-22: today's argv to tyu-compiler).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyMode {
    /// Default: verdict-driven emission under `--checks=undischarged`.
    On,
    /// Legacy: `--checks=all`-equivalent behavior, byte-identical images.
    Off,
}

/// Slice P4 (static-verification.md §4 Q10, FR-18): the build-time policy on
/// open and assumed obligations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyPolicy {
    /// Default: open obligations are retained (checks emitted); build succeeds.
    OpenOk,
    /// E6410: fail the build listing every open obligation with a location.
    NoOpen,
    /// E6410: fail on open obligations AND on assumed verdicts.
    NoOpenNoAssumptions,
    /// P7.3 (§Q12): `proven` — every obligation discharged, trust ∈
    /// {proof, checked}, `checked` restricted to the exact-method registry
    /// {descriptor, stack-exact} (an interval drop in tree is NOT admitted:
    /// the site stays open until P14's rederive or a developer certificate),
    /// no assumed, no open. Enforced both at tyu-compiler consumption (the trust
    /// gate) and at report composition (E6410-like failure). Single-module
    /// scope in P7 (cross-module assumption refs open until P8).
    Proven,
}

impl VerifyPolicy {
    pub fn parse(v: &str) -> Option<Self> {
        match v {
            "open-ok" => Some(VerifyPolicy::OpenOk),
            "no-open" => Some(VerifyPolicy::NoOpen),
            "no-open-no-assumptions" => Some(VerifyPolicy::NoOpenNoAssumptions),
            "proven" => Some(VerifyPolicy::Proven),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            VerifyPolicy::OpenOk => "open-ok",
            VerifyPolicy::NoOpen => "no-open",
            VerifyPolicy::NoOpenNoAssumptions => "no-open-no-assumptions",
            VerifyPolicy::Proven => "proven",
        }
    }

    /// Whether the policy is `proven` (the tyu-compiler trust gate is enabled).
    pub const fn is_proven(self) -> bool {
        matches!(self, VerifyPolicy::Proven)
    }
}

impl std::str::FromStr for VerifyPolicy {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        VerifyPolicy::parse(s).ok_or_else(|| {
            format!(
                "unknown verify_policy '{}': expected 'open-ok', 'no-open', 'no-open-no-assumptions', or 'proven'",
                s
            )
        })
    }
}

impl<'de> serde::Deserialize<'de> for VerifyPolicy {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        std::str::FromStr::from_str(&s).map_err(serde::de::Error::custom)
    }
}

impl VerifyMode {
    pub fn parse(v: &str) -> Option<Self> {
        match v {
            "on" => Some(VerifyMode::On),
            "off" => Some(VerifyMode::Off),
            _ => None,
        }
    }
}

pub fn parse() -> Command {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        print_usage();
        return Command::Help;
    }

    match args[1].as_str() {
        "build" => parse_build(&args[2..]),
        "run" => parse_run(&args[2..]),
        "test" => parse_test(&args[2..]),
        "deploy" => parse_deploy(&args[2..]),
        "platform" => parse_platform(&args[2..]),
        "toolchain" => parse_toolchain(&args[2..]),
        "proof" => parse_proof(&args[2..]),
        "cert" => parse_cert(&args[2..]),
        "doctor" => parse_doctor(&args[2..]),
        "clean" => Command::Clean,
        "--help" | "-h" => {
            print_usage();
            Command::Help
        }
        other => {
            eprintln!("tyu: unknown command '{}'", other);
            Command::Usage
        }
    }
}

fn print_usage() {
    eprintln!("usage: tyu <command> [options]");
    eprintln!();
    eprintln!("Commands:");
    eprintln!("  build    Compile, assemble, and link an image");
    eprintln!("  run      Build and execute an image");
    eprintln!("  test     Discover and run test suites");
    eprintln!("  platform Inspect discovered platform packs");
    eprintln!("  proof    Scaffold / drive the developer-proof pipeline (P6)");
    eprintln!("  clean    Remove build artifacts");
    eprintln!();
    eprintln!("Build/Run options:");
    eprintln!("  --target=<triple>   Target triple");
    eprintln!("  --platform=<name>   Platform pack name");
    eprintln!("  --isa=<arch>        ISA filter for platform packs");
    eprintln!("  --profile=<name>    Build profile from tyu.toml [profile.<name>]");
    eprintln!(
        "  --sysroot=<dir>     Sysroot directory (flag > TYU_SYSROOT env > cwd/sysroot, FR-21)"
    );
    eprintln!("  --out-dir=<dir>     Output directory");
    eprintln!("  -I <dir>            Add include directory");
    eprintln!("  --verify=on|off     Verdict-driven checks (default on; off = legacy path)");
    eprintln!(
        "  --verify-policy=open-ok|no-open|no-open-no-assumptions|proven\n                      Open/assumed/proven policy (default open-ok)"
    );
    eprintln!(
        "  --verify-tool=lean    P6: run the developer-proof pipeline (generated\n                      statements + lake package; harvest in P7)"
    );
    eprintln!(
        "  --proven-no-candidates  P10: under --verify-policy=proven (build and\n                      deploy), fail when any discharged certificate is\n                      candidate-authored (default off)"
    );
    eprintln!(
        "  --elide-stack-guards  Slice P7: two-pass elision of the x86 data-stack\n                      overflow guards, legal only when the image-level\n                      stack-budget(main) verdict is discharged (report:\n                      contexts.stack.guards = elided). Requires --verify=on"
    );
    eprintln!();
    eprintln!("Test options:");
    eprintln!("  --target=<triple>   Target triple (default: x86_64-unknown-linux-gnu)");
    eprintln!("  --platform=<name>   Platform pack name");
    eprintln!("  --isa=<arch>        ISA filter for platform packs");
    eprintln!("  --all-targets       Run on all supported targets");
    eprintln!("  --all-platforms     Run all discovered QEMU-capable platform packs");
    eprintln!("  --filter=<pat>      Only run suites matching pattern");
    eprintln!("  --manifest=<path>   Path to manifest.toml");
    eprintln!(
        "  --mode=<mode>       Link/load mode: static|dynamic (default: dynamic for QEMU targets)"
    );
    eprintln!("  --qualify           Fail when required coverage axes are uncovered");
    eprintln!("  --format=<mode>     Report format: human|json (default: human)");
    eprintln!("  --report-out=<path> Write structured report JSON to path");
    eprintln!();
    eprintln!("Platform options:");
    eprintln!("  tyu platform list                    List discovered packs");
    eprintln!("  tyu platform info <name> [--isa=A]   Show pack details");
    eprintln!("  tyu platform lint <name> [--all]     Validate a pack");
    eprintln!("  tyu platform new <name>              Scaffold a pack");
    eprintln!();
    eprintln!("Deploy options:");
    eprintln!("  --commit-otp        Request the guarded OTP commit path");
    eprintln!();
    eprintln!("Toolchain options:");
    eprintln!("  tyu toolchain check <target>   Resolve and report tool paths");
    eprintln!();
    eprintln!("Doctor options:");
    eprintln!("  tyu doctor [--tier=hosted|metal|proof|all] [--format=human|json]\n                      [--platform=<triple>] [--json-out=<path>] [--fix]\n                      Tier-scoped health check (D01-D12)\n                      --fix: auto-executes only the elan bootstrap; all other\n                      fixes are printed (never sudo). exit: 0 pass, 1 warn,\n                      2 any fail, 3 internal (FR-15).");
    eprintln!();
    eprintln!("Proof options:");
    eprintln!("  tyu proof init [--dir=<root>] [input.mod]   Scaffold the developer\n                      proofs/ directory (idempotent)");
    eprintln!("  tyu proof fill [--dir=<root>] [input.mod]\n                      P10: generate candidate proofs into proofs/candidates/");
    eprintln!();
    eprintln!("Cert options:");
    eprintln!(
        "  tyu cert verify [--image=<path>] [--key-sign=<keyref>] <pkg>\n                      P11.3: verify a certification package (B4->B1->B2->B3, fail-fast)"
    );
    eprintln!("  tyu cert show <pkg>    Render trust counts, claims, TCB boundary");
    eprintln!("  tyu cert diff <a> <b>   Structural comparison of two packages");
    eprintln!("Run-specific options:");
    eprintln!("  --timeout=<secs>    Maximum execution time (default: 10)");
    eprintln!("  --runner=<mode>     Runner: native|qemu (default: auto)");
    eprintln!("  --mode=<mode>       Link/load mode: static|dynamic");
    eprintln!("  --metal-sign-key=<keyref> Provision Tier-1 firmware HMAC key");
    eprintln!("  --metal-kek=<keyref>      Encrypt dynamic .lmod with a firmware KEK");
    eprintln!("  --metal-encrypt=<mode>    Metal encryption mode: fleet|device (default: fleet)");
}

fn parse_common(args: &[String], extra_known: &[&str]) -> Result<CommonArgs, ()> {
    let mut target: Option<Target> = None;
    let mut platform: Option<String> = None;
    let mut isa: Option<String> = None;
    let mut input: Option<PathBuf> = None;
    let mut include_dirs: Vec<PathBuf> = Vec::new();
    let mut sysroot: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut profile: Option<String> = None;
    let mut mode: Option<BuildMode> = None;
    let mut metal_sign_key: Option<String> = None;
    let mut metal_kek: Option<String> = None;
    let mut metal_encrypt_mode: Option<EncryptMode> = None;
    let mut verbose = false;
    let mut verify = VerifyMode::On;
    let mut verify_policy = VerifyPolicy::OpenOk;
    let mut verify_manifest: Option<PathBuf> = None;
    let mut elide_stack_guards = false;
    let mut verify_tool: Option<VerifyTool> = None;
    let mut proven_no_candidates = false;

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "-v" || a == "--verbose" {
            verbose = true;
        } else if let Some(val) = a.strip_prefix("--verify-tool=") {
            verify_tool = match VerifyTool::parse(val) {
                Some(t) => Some(t),
                None => {
                    eprintln!("tyu: invalid --verify-tool '{}' (expected lean)", val);
                    return Err(());
                }
            };
        } else if a == "--proven-no-candidates" {
            proven_no_candidates = true;
        } else if let Some(val) = a.strip_prefix("--target=") {
            let tb = val.as_bytes();
            target = Target::parse(tb);
            if target.is_none() {
                eprintln!("tyu: unknown target '{}'", val);
                return Err(());
            }
        } else if a == "--platform" {
            i += 1;
            if i < args.len() {
                platform = Some(args[i].clone());
            } else {
                eprintln!("tyu: --platform requires a value");
                return Err(());
            }
        } else if a == "--isa" {
            i += 1;
            if i < args.len() {
                isa = Some(args[i].clone());
            } else {
                eprintln!("tyu: --isa requires a value");
                return Err(());
            }
        } else if let Some(val) = a.strip_prefix("--platform=") {
            platform = Some(val.to_string());
        } else if let Some(val) = a.strip_prefix("--isa=") {
            isa = Some(val.to_string());
        } else if let Some(val) = a.strip_prefix("--profile=") {
            profile = Some(val.to_string());
        } else if let Some(val) = a.strip_prefix("--mode=") {
            mode = BuildMode::parse(val);
            if mode.is_none() {
                eprintln!("tyu: invalid --mode '{}'", val);
                return Err(());
            }
        } else if let Some(val) = a.strip_prefix("--metal-sign-key=") {
            metal_sign_key = Some(val.to_string());
        } else if let Some(val) = a.strip_prefix("--metal-kek=") {
            metal_kek = Some(val.to_string());
        } else if let Some(val) = a
            .strip_prefix("--metal-encrypt=")
            .or_else(|| a.strip_prefix("--metal-enc="))
        {
            metal_encrypt_mode = match val {
                "fleet" => Some(EncryptMode::Fleet),
                "device" => Some(EncryptMode::Device),
                _ => {
                    eprintln!("tyu: invalid --metal-encrypt '{}'", val);
                    return Err(());
                }
            };
        } else if let Some(val) = a.strip_prefix("--verify=") {
            verify = match VerifyMode::parse(val) {
                Some(v) => v,
                None => {
                    eprintln!("tyu: invalid --verify '{}' (expected on|off)", val);
                    return Err(());
                }
            };
        } else if let Some(val) = a.strip_prefix("--verify-policy=") {
            verify_policy = match VerifyPolicy::parse(val) {
                Some(p) => p,
                None => {
                    eprintln!(
                        "tyu: invalid --verify-policy '{}' (expected open-ok|no-open|no-open-no-assumptions|proven)",
                        val
                    );
                    return Err(());
                }
            };
        } else if let Some(val) = a.strip_prefix("--verify-manifest=") {
            verify_manifest = Some(PathBuf::from(val));
        } else if a == "--elide-stack-guards" {
            elide_stack_guards = true;
        } else if let Some(val) = a.strip_prefix("--sysroot=") {
            sysroot = Some(PathBuf::from(val));
        } else if let Some(val) = a.strip_prefix("--out-dir=") {
            out_dir = Some(PathBuf::from(val));
        } else if a == "-I" {
            i += 1;
            if i < args.len() {
                include_dirs.push(PathBuf::from(&args[i]));
            } else {
                eprintln!("tyu: -I requires a value");
                return Err(());
            }
        } else if a.starts_with('-') {
            // Unknown flags are an error on every subcommand (BUG-009).  The
            // only exceptions are flags the caller's own loop handles.
            if !flag_known(a, extra_known) {
                eprintln!("tyu: unknown option '{}'", a);
                return Err(());
            }
        } else {
            input = Some(PathBuf::from(a));
        }
        i += 1;
    }

    let target = target.unwrap_or(Target::X86_64UnknownLinuxGnu);
    let out_dir = out_dir.unwrap_or_else(|| {
        let triple = std::str::from_utf8(target.triple()).unwrap();
        PathBuf::from("target").join("tyu").join(triple)
    });

    // Slice P7 (Q5): guard elision is a *verification verdict* — the legacy
    // all-checks mode (`--verify=off`) has no discharge authority to elide
    // against. Fail loudly rather than silently building a guarded image
    // when the caller asked for elision.
    if elide_stack_guards && verify == VerifyMode::Off {
        eprintln!(
            "tyu: --elide-stack-guards requires --verify=on \
             (guard elision is a verification verdict; --verify=off is the legacy all-checks path)"
        );
        return Err(());
    }

    Ok(CommonArgs {
        verbose,
        target,
        platform,
        isa,
        input,
        include_dirs,
        sysroot,
        out_dir,
        profile,
        mode,
        metal_sign_key,
        metal_kek,
        metal_encrypt_mode,
        verify,
        verify_policy,
        verify_manifest,
        elide_stack_guards,
        verify_tool,
        proven_no_candidates,
    })
}

/// True when the flag `a` is one the caller's own loop handles: an exact
/// match, or a prefix match for value-taking flags (listed with a trailing
/// `=`).
fn flag_known(a: &str, known: &[&str]) -> bool {
    known.iter().any(|k| {
        if a == *k {
            return true;
        }
        k.ends_with('=') && a.starts_with(k)
    })
}

struct CommonArgs {
    target: Target,
    platform: Option<String>,
    isa: Option<String>,
    input: Option<PathBuf>,
    include_dirs: Vec<PathBuf>,
    sysroot: Option<PathBuf>,
    out_dir: PathBuf,
    profile: Option<String>,
    mode: Option<BuildMode>,
    metal_sign_key: Option<String>,
    metal_kek: Option<String>,
    metal_encrypt_mode: Option<EncryptMode>,
    verbose: bool,
    verify: VerifyMode,
    verify_policy: VerifyPolicy,
    verify_manifest: Option<PathBuf>,
    elide_stack_guards: bool,
    verify_tool: Option<VerifyTool>,
    proven_no_candidates: bool,
}

fn parse_build(args: &[String]) -> Command {
    let common = match parse_common(args, &[]) {
        Ok(c) => c,
        Err(()) => return Command::Usage,
    };
    let input = match common.input {
        Some(p) => p,
        None => {
            eprintln!("tyu: build requires an input .mod file");
            return Command::Usage;
        }
    };
    Command::Build(BuildArgs {
        target: common.target,
        platform: common.platform,
        isa: common.isa,
        input,
        include_dirs: common.include_dirs,
        sysroot: common.sysroot,
        out_dir: common.out_dir,
        profile: common.profile,
        feature_set: FeatureSet::default(), // resolved in main.rs
        mode: common.mode,
        metal_sign_key: common.metal_sign_key,
        metal_kek: common.metal_kek,
        metal_encrypt_mode: common.metal_encrypt_mode,
        verbose: common.verbose,
        verify: common.verify,
        proven_no_candidates: common.proven_no_candidates,
        verify_policy: common.verify_policy,
        verify_manifest: common.verify_manifest,
        elide_stack_guards: common.elide_stack_guards,
        verify_tool: common.verify_tool,
    })
}

fn parse_run(args: &[String]) -> Command {
    let common = match parse_common(args, &["--timeout=", "--runner="]) {
        Ok(c) => c,
        Err(()) => return Command::Usage,
    };
    let mut timeout = Duration::from_secs(10);
    let mut runner_override: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(val) = a.strip_prefix("--timeout=") {
            let secs: u64 = match val.parse() {
                Ok(v) => v,
                Err(_) => {
                    eprintln!("tyu: invalid --timeout");
                    return Command::Usage;
                }
            };
            timeout = Duration::from_secs(secs);
        } else if let Some(val) = a.strip_prefix("--runner=") {
            runner_override = Some(val.to_string());
        }
        i += 1;
    }

    let input = match common.input {
        Some(p) => p,
        None => {
            eprintln!("tyu: run requires an input .mod file");
            return Command::Usage;
        }
    };

    Command::Run(RunArgs {
        target: common.target,
        platform: common.platform,
        isa: common.isa,
        input,
        include_dirs: common.include_dirs,
        sysroot: common.sysroot,
        out_dir: common.out_dir,
        profile: common.profile,
        feature_set: FeatureSet::default(),
        timeout,
        runner_override,
        mode: common.mode,
        metal_sign_key: common.metal_sign_key,
        metal_kek: common.metal_kek,
        metal_encrypt_mode: common.metal_encrypt_mode,
        verbose: common.verbose,
        verify: common.verify,
        verify_policy: common.verify_policy,
        verify_manifest: common.verify_manifest,
        elide_stack_guards: common.elide_stack_guards,
        verify_tool: common.verify_tool,
        proven_no_candidates: common.proven_no_candidates,
    })
}

fn parse_test(args: &[String]) -> Command {
    let mut target: Option<Target> = None;
    let mut target_explicit = false;
    let mut platform: Option<String> = None;
    let mut isa: Option<String> = None;
    let mut all_targets = false;
    let mut all_platforms = false;
    let mut filter: Option<String> = None;
    let mut manifest_path: Option<PathBuf> = None;
    let mut profile: Option<String> = None;
    let mut features: Option<FeatureSet> = None;
    let mut qualify = false;
    let mut format = ReportFormat::Human;
    let mut report_out: Option<PathBuf> = None;
    let mut mode: Option<BuildMode> = None;

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(val) = a.strip_prefix("--target=") {
            target_explicit = true;
            let tb = val.as_bytes();
            target = Target::parse(tb);
            if target.is_none() {
                eprintln!("tyu: unknown target '{}'", val);
                return Command::Usage;
            }
        } else if let Some(val) = a.strip_prefix("--platform=") {
            platform = Some(val.to_string());
        } else if let Some(val) = a.strip_prefix("--isa=") {
            isa = Some(val.to_string());
        } else if let Some(val) = a.strip_prefix("--mode=") {
            mode = BuildMode::parse(val);
            if mode.is_none() {
                eprintln!("tyu: invalid --mode '{}' (expected static|dynamic)", val);
                return Command::Usage;
            }
        } else if let Some(val) = a.strip_prefix("--profile=") {
            profile = Some(val.to_string());
        } else if let Some(val) = a.strip_prefix("--features=") {
            let mut set = FeatureSet::empty();
            for chunk in val.split(',') {
                let f = codegen_core::Feature::parse(chunk).unwrap_or_else(|| {
                    eprintln!("tyu: unknown feature '{}'", chunk);
                    std::process::exit(1);
                });
                set = set.with(f);
            }
            features = Some(set);
        } else if let Some(val) = a.strip_prefix("--profile=") {
            profile = Some(val.to_string());
        } else if let Some(val) = a.strip_prefix("--filter=") {
            filter = Some(val.to_string());
        } else if let Some(val) = a.strip_prefix("--manifest=") {
            manifest_path = Some(PathBuf::from(val));
        } else if let Some(val) = a.strip_prefix("--format=") {
            format = match val {
                "human" => ReportFormat::Human,
                "json" => ReportFormat::Json,
                _ => {
                    eprintln!("tyu: unknown test report format '{}'", val);
                    return Command::Usage;
                }
            };
        } else if let Some(val) = a.strip_prefix("--report-out=") {
            report_out = Some(PathBuf::from(val));
        } else if a == "--qualify" {
            qualify = true;
        } else if a == "--all-targets" {
            all_targets = true;
        } else if a == "--all-platforms" {
            all_platforms = true;
        } else if a.starts_with('-') {
            eprintln!("tyu: unknown option '{}'", a);
            return Command::Usage;
        }
        i += 1;
    }

    if all_targets && all_platforms {
        eprintln!("tyu: --all-targets and --all-platforms are mutually exclusive");
        return Command::Usage;
    }

    if all_targets && (platform.is_some() || isa.is_some()) {
        eprintln!("tyu: --all-targets cannot be combined with --platform/--isa");
        return Command::Usage;
    }

    if all_platforms && (platform.is_some() || isa.is_some() || target_explicit) {
        eprintln!("tyu: --all-platforms cannot be combined with --target/--platform/--isa");
        return Command::Usage;
    }

    let mut target = target.unwrap_or(Target::X86_64UnknownLinuxGnu);
    if let Some(ref platform_name) = platform {
        let selection = match platform::resolve_platform_selection(
            &platform::workspace_root(),
            platform_name,
            isa.as_deref(),
        ) {
            Ok(selection) => selection,
            Err(e) => {
                eprintln!("tyu: {}", e);
                return Command::Usage;
            }
        };
        if target_explicit && selection.target != target {
            eprintln!(
                "tyu: --target {} and --platform {} resolve to different targets",
                std::str::from_utf8(target.triple()).unwrap_or("<invalid>"),
                platform_name,
            );
            return Command::Usage;
        }
        target = selection.target;
    }

    let manifest_path = manifest_path.unwrap_or_else(default_manifest);

    Command::Test(TestArgs {
        target,
        platform,
        isa,
        all_targets,
        all_platforms,
        filter,
        manifest_path,
        profile,
        feature_set: features.unwrap_or(FeatureSet::all()),
        qualify,
        format,
        report_out,
        mode,
    })
}

/// Default manifest path: `fixtures/manifest.toml` relative to CWD.
fn default_manifest() -> PathBuf {
    PathBuf::from("fixtures").join("manifest.toml")
}

fn parse_deploy(args: &[String]) -> Command {
    let common = match parse_common(
        args,
        &[
            "--encrypt=",
            "--key-encrypt=",
            "--key-sign=",
            "--device-keys=",
            "--sign",
            "--commit-otp",
            "--verify-policy=",
            "--verify-manifest=",
        ],
    ) {
        Ok(c) => c,
        Err(()) => return Command::Usage,
    };
    let mut enc_mode = EncryptMode::None;
    let mut key_encrypt: Option<String> = None;
    let mut key_sign: Option<String> = None;
    let mut sign = false;
    let mut commit_otp = false;
    let mut device_keys_dir: Option<PathBuf> = None;
    let mut verify_policy = DeployVerifyPolicy::default();
    let mut verify_manifest: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(val) = a.strip_prefix("--encrypt=") {
            enc_mode = match val {
                "none" => EncryptMode::None,
                "fleet" => EncryptMode::Fleet,
                "device" => EncryptMode::Device,
                _ => {
                    eprintln!("tyu: unknown encrypt mode '{}'", val);
                    return Command::Usage;
                }
            };
        } else if let Some(val) = a.strip_prefix("--key-encrypt=") {
            key_encrypt = Some(val.to_string());
        } else if let Some(val) = a.strip_prefix("--key-sign=") {
            key_sign = Some(val.to_string());
        } else if let Some(val) = a.strip_prefix("--device-keys=") {
            device_keys_dir = Some(PathBuf::from(val));
        } else if let Some(val) = a.strip_prefix("--verify-manifest=") {
            verify_manifest = Some(PathBuf::from(val));
        } else if let Some(val) = a.strip_prefix("--verify-policy=") {
            verify_policy = match val {
                "open-ok" => DeployVerifyPolicy::OpenOk,
                "no-open" => DeployVerifyPolicy::NoOpen,
                "proven" => DeployVerifyPolicy::Proven,
                _ => {
                    eprintln!(
                        "tyu: unknown deploy verify policy '{}' (open-ok|no-open|proven)",
                        val
                    );
                    return Command::Usage;
                }
            };
        } else if a == "--sign" {
            sign = true;
        } else if a == "--commit-otp" {
            commit_otp = true;
        }
        i += 1;
    }

    let input = match common.input {
        Some(p) => p,
        None => {
            eprintln!("tyu: deploy requires an input .mod file");
            return Command::Usage;
        }
    };

    Command::Deploy(DeployArgs {
        target: common.target,
        platform: common.platform,
        isa: common.isa,
        input,
        include_dirs: common.include_dirs,
        sysroot: common.sysroot,
        out_dir: common.out_dir,
        enc_mode,
        key_encrypt,
        key_sign,
        sign,
        commit_otp,
        device_keys_dir,
        profile: common.profile,
        verify_policy,
        verify_manifest,
        feature_set: FeatureSet::default(),
        proven_no_candidates: common.proven_no_candidates,
    })
}

fn parse_platform(args: &[String]) -> Command {
    if args.is_empty() {
        eprintln!("tyu: platform requires a subcommand");
        print_usage();
        return Command::Usage;
    }

    match args[0].as_str() {
        "list" => Command::Platform(PlatformArgs::List),
        "info" => {
            let mut name: Option<String> = None;
            let mut isa: Option<String> = None;
            let mut i = 1;
            while i < args.len() {
                let a = &args[i];
                if let Some(val) = a.strip_prefix("--isa=") {
                    isa = Some(val.to_string());
                } else if a == "--isa" {
                    i += 1;
                    if i < args.len() {
                        isa = Some(args[i].clone());
                    } else {
                        eprintln!("tyu: --isa requires a value");
                        return Command::Usage;
                    }
                } else if a.starts_with('-') {
                    eprintln!("tyu: unknown option '{}'", a);
                    return Command::Usage;
                } else if name.is_none() {
                    name = Some(a.clone());
                }
                i += 1;
            }

            match name {
                Some(name) => Command::Platform(PlatformArgs::Info { name, isa }),
                None => {
                    eprintln!("tyu: platform info requires a pack name");
                    Command::Usage
                }
            }
        }
        "lint" => {
            let mut name: Option<String> = None;
            let mut all = false;
            let mut i = 1;
            while i < args.len() {
                let a = &args[i];
                if a == "--all" {
                    all = true;
                } else if a.starts_with('-') {
                    eprintln!("tyu: unknown option '{}'", a);
                    return Command::Usage;
                } else if name.is_none() {
                    name = Some(a.clone());
                }
                i += 1;
            }

            match name {
                Some(name) => Command::Platform(PlatformArgs::Lint { name, all }),
                None => {
                    eprintln!("tyu: platform lint requires a pack name");
                    Command::Usage
                }
            }
        }
        "new" => {
            if args.len() != 2 {
                eprintln!("tyu: platform new requires a pack name");
                return Command::Usage;
            }
            let name = args[1].clone();
            Command::Platform(PlatformArgs::New { name })
        }
        other => {
            eprintln!("tyu: unknown platform subcommand '{}'", other);
            Command::Usage
        }
    }
}

fn parse_toolchain(args: &[String]) -> Command {
    if args.is_empty() || args[0] != "check" {
        eprintln!("tyu: usage: tyu toolchain check <target>");
        return Command::Usage;
    }
    if args.len() < 2 {
        eprintln!("tyu: toolchain check requires a target triple or alias");
        return Command::Usage;
    }
    Command::ToolchainCheck(ToolchainCheckArgs {
        target: args[1].clone(),
    })
}

/// `tyu doctor [--tier=hosted|metal|proof|all] [--format=human|json]
///  [--platform=<triple>] [--json-out=<path>] [--fix]`
fn parse_doctor(args: &[String]) -> Command {
    let mut tier = DoctorTier::All;
    let mut format = DoctorFormat::Human;
    let mut platform: Option<codegen_core::Target> = None;
    let mut json_out: Option<String> = None;
    let mut fix = false;

    for a in args {
        if let Some(v) = a.strip_prefix("--tier=") {
            tier = match v {
                "hosted" => DoctorTier::Hosted,
                "metal" => DoctorTier::Metal,
                "proof" => DoctorTier::Proof,
                "all" => DoctorTier::All,
                _ => {
                    eprintln!("tyu: doctor --tier must be hosted|metal|proof|all, got '{v}'");
                    return Command::Usage;
                }
            };
        } else if let Some(v) = a.strip_prefix("--format=") {
            format = match v {
                "human" => DoctorFormat::Human,
                "json" => DoctorFormat::Json,
                _ => {
                    eprintln!("tyu: doctor --format must be human|json, got '{v}'");
                    return Command::Usage;
                }
            };
        } else if let Some(v) = a.strip_prefix("--platform=") {
            match codegen_core::Target::parse(v.as_bytes()) {
                Some(t) => platform = Some(t),
                None => {
                    eprintln!("tyu: doctor --platform: unknown triple '{v}'");
                    return Command::Usage;
                }
            }
        } else if let Some(v) = a.strip_prefix("--json-out=") {
            json_out = Some(v.to_string());
        } else if a == "--fix" {
            // S8: --fix auto-executes ONLY the elan bootstrap (FR-16); every
            // other fix is printed as the platform-appropriate command.
            // TYU_DOCTOR_FIX_DRY_RUN=1 renders without executing (test seam).
            fix = true;
        } else {
            eprintln!("tyu: doctor: unknown option '{a}' (see `tyu doctor` help)");
            return Command::Usage;
        }
    }

    Command::Doctor(DoctorArgs {
        tier,
        format,
        platform,
        json_out,
        fix,
    })
}

/// `tyu proof init [--dir=<root>] [input.mod]` and `tyu proof fill`
/// (PLAN-VERIFY-3 P6.1; FR-6). Unknown flags are a usage error (BUG-009).
fn parse_proof(args: &[String]) -> Command {
    if args.is_empty() {
        eprintln!("tyu: usage: tyu proof init [--dir=<root>] [input.mod] | tyu proof fill [--dir=<root>] [input.mod]");
        return Command::Usage;
    }
    match args[0].as_str() {
        "init" => {
            let mut dir: Option<PathBuf> = None;
            let mut input: Option<PathBuf> = None;
            let mut i = 1;
            while i < args.len() {
                let a = &args[i];
                if a == "--dir" {
                    i += 1;
                    if i < args.len() {
                        dir = Some(PathBuf::from(&args[i]));
                    } else {
                        eprintln!("tyu: proof init --dir requires a value");
                        return Command::Usage;
                    }
                } else if let Some(val) = a.strip_prefix("--dir=") {
                    dir = Some(PathBuf::from(val));
                } else if a.starts_with('-') {
                    eprintln!("tyu: unknown option '{}'", a);
                    return Command::Usage;
                } else if input.is_none() {
                    input = Some(PathBuf::from(a));
                }
                i += 1;
            }
            Command::Proof(ProofArgs::Init { dir, input })
        }
        "fill" => {
            let mut dir: Option<PathBuf> = None;
            let mut input: Option<PathBuf> = None;
            let mut fill_budget: Option<u32> = None;
            let mut target = codegen_core::Target::X86_64UnknownNone;
            let mut i = 1;
            while i < args.len() {
                let a = &args[i];
                if a == "--dir" {
                    i += 1;
                    if i < args.len() {
                        dir = Some(PathBuf::from(&args[i]));
                    } else {
                        eprintln!("tyu: proof fill --dir requires a value");
                        return Command::Usage;
                    }
                } else if let Some(val) = a.strip_prefix("--dir=") {
                    dir = Some(PathBuf::from(val));
                } else if let Some(val) = a.strip_prefix("--fill-budget=") {
                    fill_budget = match val.parse::<u32>() {
                        Ok(n) if n > 0 => Some(n),
                        _ => {
                            eprintln!(
                                "tyu: invalid --fill-budget '{}' (expected a positive number of seconds)",
                                val
                            );
                            return Command::Usage;
                        }
                    };
                } else if let Some(val) = a.strip_prefix("--target=") {
                    target = match codegen_core::Target::parse(val.as_bytes()) {
                        Some(t) => t,
                        None => {
                            eprintln!("tyu: unknown target '{}'", val);
                            return Command::Usage;
                        }
                    };
                } else if a.starts_with('-') {
                    eprintln!("tyu: unknown option '{}'", a);
                    return Command::Usage;
                } else if input.is_none() {
                    input = Some(PathBuf::from(a));
                }
                i += 1;
            }
            Command::Proof(ProofArgs::Fill {
                dir,
                input,
                fill_budget,
                target,
            })
        }
        other => {
            eprintln!(
                "tyu: unknown proof subcommand '{}' (expected init|fill)",
                other
            );
            Command::Usage
        }
    }
}

/// `tyu cert verify [--image=<path>] [--key-sign=<keyref>] <pkg>`, `tyu cert
/// show <pkg>`, `tyu cert diff <a> <b>` (PLAN-VERIFY-3 P11.3, FR-9). Unknown
/// flags are a usage error (BUG-009).
fn parse_cert(args: &[String]) -> Command {
    if args.is_empty() {
        eprintln!(
            "tyu: usage: tyu cert verify [--image=<path>] [--key-sign=<keyref>] <pkg> | \
             tyu cert show <pkg> | tyu cert diff <a> <b>"
        );
        return Command::Usage;
    }
    match args[0].as_str() {
        "verify" => {
            let mut pkg: Option<PathBuf> = None;
            let mut image: Option<PathBuf> = None;
            let mut key_sign: Option<String> = None;
            let mut i = 1;
            while i < args.len() {
                let a = &args[i];
                if let Some(val) = a.strip_prefix("--image=") {
                    image = Some(PathBuf::from(val));
                } else if a == "--image" {
                    i += 1;
                    if i < args.len() {
                        image = Some(PathBuf::from(&args[i]));
                    } else {
                        eprintln!("tyu: cert verify --image requires a value");
                        return Command::Usage;
                    }
                } else if let Some(val) = a.strip_prefix("--key-sign=") {
                    key_sign = Some(val.to_string());
                } else if a.starts_with('-') {
                    eprintln!("tyu: unknown option '{}'", a);
                    return Command::Usage;
                } else if pkg.is_none() {
                    pkg = Some(PathBuf::from(a));
                } else {
                    eprintln!(
                        "tyu: cert verify takes exactly one package directory (got extra '{}')",
                        a
                    );
                    return Command::Usage;
                }
                i += 1;
            }
            match pkg {
                Some(pkg) => Command::Cert(CertArgs::Verify {
                    pkg,
                    image,
                    key_sign,
                }),
                None => {
                    eprintln!("tyu: cert verify requires a package directory");
                    Command::Usage
                }
            }
        }
        "show" => {
            if args.len() != 2 || args[1].starts_with('-') {
                eprintln!("tyu: usage: tyu cert show <pkg>");
                return Command::Usage;
            }
            Command::Cert(CertArgs::Show {
                pkg: PathBuf::from(&args[1]),
            })
        }
        "diff" => {
            if args.len() != 3 {
                eprintln!("tyu: usage: tyu cert diff <pkg-a> <pkg-b>");
                return Command::Usage;
            }
            Command::Cert(CertArgs::Diff {
                a: PathBuf::from(&args[1]),
                b: PathBuf::from(&args[2]),
            })
        }
        other => {
            eprintln!(
                "tyu: unknown cert subcommand '{}' (expected verify|show|diff)",
                other
            );
            Command::Usage
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_platform_new() {
        match parse_platform(&strings(&["new", "demo"])) {
            Command::Platform(PlatformArgs::New { name }) => assert_eq!(name, "demo"),
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn parses_deploy_commit_otp_flag() {
        match parse_deploy(&strings(&["--commit-otp", "module.mod"])) {
            Command::Deploy(args) => assert!(args.commit_otp),
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn parses_test_mode_static_and_dynamic() {
        match parse_test(&strings(&["--mode=static"])) {
            Command::Test(args) => assert_eq!(args.mode, Some(BuildMode::Static)),
            other => panic!("unexpected command: {:?}", other),
        }
        match parse_test(&strings(&["--mode=dynamic"])) {
            Command::Test(args) => assert_eq!(args.mode, Some(BuildMode::Dynamic)),
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn test_mode_defaults_to_none() {
        match parse_test(&strings(&["--target=x86_64-unknown-none"])) {
            Command::Test(args) => assert_eq!(args.mode, None),
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn invalid_test_mode_is_usage_error() {
        assert!(matches!(
            parse_test(&strings(&["--mode=sideways"])),
            Command::Usage
        ));
    }

    #[test]
    fn unknown_test_flag_is_usage_error() {
        assert!(matches!(
            parse_test(&strings(&["--definitely-not-a-flag"])),
            Command::Usage
        ));
    }

    // -----------------------------------------------------------------------
    // BUG-009: unknown flags are an error on every subcommand, not skipped.
    // -----------------------------------------------------------------------

    #[test]
    fn unknown_build_flag_is_usage_error() {
        assert!(matches!(
            parse_build(&strings(&["--check=all", "Main.mod"])),
            Command::Usage
        ));
        assert!(matches!(
            parse_build(&strings(&["--definitely-not-a-flag", "Main.mod"])),
            Command::Usage
        ));
    }

    #[test]
    fn unknown_run_flag_is_usage_error() {
        assert!(matches!(
            parse_run(&strings(&["--check=all", "Main.tyu"])),
            Command::Usage
        ));
    }

    #[test]
    fn unknown_deploy_flag_is_usage_error() {
        assert!(matches!(
            parse_deploy(&strings(&["--definitely-not-a-flag", "Main.mod"])),
            Command::Usage
        ));
    }

    #[test]
    fn unknown_platform_info_flag_is_usage_error() {
        assert!(matches!(
            parse_platform(&strings(&["info", "demo", "--definitely-not-a-flag"])),
            Command::Usage
        ));
    }

    // -----------------------------------------------------------------------
    // BUG-013: invalid flag VALUES are an error, not warn-and-continue — a
    // typo'd --target must not silently build for the default target.
    // -----------------------------------------------------------------------

    #[test]
    fn unknown_target_value_is_usage_error() {
        assert!(matches!(
            parse_build(&strings(&["--target=x86_64-unknown-none-typo", "Main.mod"])),
            Command::Usage
        ));
        assert!(matches!(
            parse_run(&strings(&["--target=not-a-target", "Main.tyu"])),
            Command::Usage
        ));
    }

    #[test]
    fn invalid_mode_value_is_usage_error() {
        assert!(matches!(
            parse_build(&strings(&["--mode=stats", "Main.mod"])),
            Command::Usage
        ));
    }

    #[test]
    fn invalid_metal_encrypt_value_is_usage_error() {
        assert!(matches!(
            parse_build(&strings(&["--metal-encrypt=devise", "Main.mod"])),
            Command::Usage
        ));
    }

    #[test]
    fn trailing_valueless_flag_is_usage_error() {
        assert!(matches!(
            parse_build(&strings(&["Main.mod", "--platform"])),
            Command::Usage
        ));
        assert!(matches!(
            parse_build(&strings(&["Main.mod", "--isa"])),
            Command::Usage
        ));
        assert!(matches!(
            parse_build(&strings(&["Main.mod", "-I"])),
            Command::Usage
        ));
    }

    #[test]
    fn valid_flag_values_still_parse() {
        match parse_build(&strings(&[
            "--target=x86_64-unknown-none",
            "--mode=static",
            "--metal-encrypt=device",
            "Main.mod",
        ])) {
            Command::Build(args) => {
                assert_eq!(args.target, Target::X86_64UnknownNone);
                assert_eq!(args.mode, Some(BuildMode::Static));
                assert_eq!(args.metal_encrypt_mode, Some(EncryptMode::Device));
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn run_specific_flags_still_parse() {
        match parse_run(&strings(&["--timeout=5", "--runner=qemu", "Main.tyu"])) {
            Command::Run(args) => {
                assert_eq!(args.timeout, Duration::from_secs(5));
                assert_eq!(args.runner_override.as_deref(), Some("qemu"));
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn deploy_specific_flags_still_parse() {
        match parse_deploy(&strings(&[
            "--sign",
            "--commit-otp",
            "--encrypt=fleet",
            "--key-sign=k1",
            "Main.mod",
        ])) {
            Command::Deploy(args) => {
                assert!(args.sign);
                assert!(args.commit_otp);
                assert_eq!(args.enc_mode, EncryptMode::Fleet);
                assert_eq!(args.key_sign.as_deref(), Some("k1"));
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn parses_test_platform_selection() {
        match parse_test(&strings(&[
            "--platform=rp2350",
            "--isa=arm",
            "--manifest=fixtures/manifest.toml",
        ])) {
            Command::Test(args) => {
                assert!(args.platform.as_deref() == Some("rp2350"));
                assert!(args.isa.as_deref() == Some("arm"));
                assert_eq!(args.target, codegen_core::Target::ArmV7MUnknownNone);
                assert!(!args.all_platforms);
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn parses_test_all_platforms() {
        match parse_test(&strings(&[
            "--all-platforms",
            "--manifest=fixtures/manifest.toml",
        ])) {
            Command::Test(args) => {
                assert!(args.all_platforms);
                assert!(args.platform.is_none());
                assert!(args.isa.is_none());
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn parses_test_qualify_and_report_options() {
        match parse_test(&strings(&[
            "--qualify",
            "--format=json",
            "--report-out=/tmp/tyu-report.json",
            "--manifest=fixtures/manifest.toml",
        ])) {
            Command::Test(args) => {
                assert!(args.qualify);
                assert_eq!(args.format, ReportFormat::Json);
                assert_eq!(
                    args.report_out.as_deref(),
                    Some(Path::new("/tmp/tyu-report.json"))
                );
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    // -----------------------------------------------------------------------
    // P6: `proof init` / `proof fill` and `--verify-tool`
    // -----------------------------------------------------------------------

    #[test]
    fn parses_proof_init_dir_and_input() {
        match parse_proof(&strings(&["init", "--dir=/tmp/p", "Main.mod"])) {
            Command::Proof(ProofArgs::Init { dir, input }) => {
                assert_eq!(dir.as_deref(), Some(Path::new("/tmp/p")));
                assert_eq!(input.as_deref(), Some(Path::new("Main.mod")));
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn parses_proof_init_bare() {
        match parse_proof(&strings(&["init"])) {
            Command::Proof(ProofArgs::Init {
                dir: None,
                input: None,
            }) => {}
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn parses_proof_fill() {
        match parse_proof(&strings(&["fill"])) {
            Command::Proof(ProofArgs::Fill {
                dir: None,
                input: None,
                fill_budget: None,
                target,
            }) => assert_eq!(target, codegen_core::Target::X86_64UnknownNone),
            other => panic!("unexpected command: {:?}", other),
        }
        match parse_proof(&strings(&[
            "fill",
            "--dir=/tmp/p",
            "Main.mod",
            "--fill-budget=30",
            "--target=armv7m-unknown-none",
        ])) {
            Command::Proof(ProofArgs::Fill {
                dir,
                input,
                fill_budget,
                target,
            }) => {
                assert_eq!(dir.as_deref(), Some(std::path::Path::new("/tmp/p")));
                assert_eq!(input.as_deref(), Some(std::path::Path::new("Main.mod")));
                assert_eq!(fill_budget, Some(30));
                assert_eq!(target, codegen_core::Target::ArmV7MUnknownNone);
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn unknown_proof_subcommand_is_usage_error() {
        assert!(matches!(parse_proof(&strings(&["hack"])), Command::Usage));
        assert!(matches!(
            parse_proof(&strings(&["init", "--bogus"])),
            Command::Usage
        ));
        assert!(matches!(
            parse_proof(&strings(&["fill", "--bogus"])),
            Command::Usage
        ));
        // `fill extra` is an input path (P10.2), not a usage error.
        assert!(matches!(
            parse_proof(&strings(&["fill", "Main.mod"])),
            Command::Proof(ProofArgs::Fill { input: Some(_), .. })
        ));
    }

    #[test]
    fn verify_tool_flag_parses_for_build() {
        match parse_build(&strings(&["--verify-tool=lean", "Main.mod"])) {
            Command::Build(args) => {
                assert_eq!(args.verify_tool, Some(VerifyTool::Lean));
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn verify_tool_defaults_to_none() {
        match parse_build(&strings(&["Main.mod"])) {
            Command::Build(args) => {
                assert_eq!(args.verify_tool, None);
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn invalid_verify_tool_is_usage_error() {
        assert!(matches!(
            parse_build(&strings(&["--verify-tool=coq", "Main.mod"])),
            Command::Usage
        ));
    }

    #[test]
    fn verify_policy_parses_proven() {
        assert_eq!(VerifyPolicy::parse("proven"), Some(VerifyPolicy::Proven));
        assert!(VerifyPolicy::Proven.is_proven());
        assert!(!VerifyPolicy::OpenOk.is_proven());
        assert!(matches!(
            parse_build(&strings(&["--verify-policy=proven", "Main.mod"])),
            Command::Build(args) if args.verify_policy == VerifyPolicy::Proven
        ));
        assert_eq!(VerifyPolicy::Proven.as_str(), "proven");
    }

    #[test]
    fn run_verify_tool_passes_through_to_build() {
        match parse_run(&strings(&["--verify-tool=lean", "Main.tyu"])) {
            Command::Run(args) => {
                assert_eq!(args.verify_tool, Some(VerifyTool::Lean));
                assert_eq!(args.to_build_args().verify_tool, Some(VerifyTool::Lean));
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    // -----------------------------------------------------------------------
    // P11.3: the `cert` subcommand
    // -----------------------------------------------------------------------

    #[test]
    fn parses_cert_verify_with_image_and_key() {
        match parse_cert(&strings(&[
            "verify",
            "out/firmware.img.tyucert",
            "--image=out/firmware.img",
            "--key-sign=k1",
        ])) {
            Command::Cert(CertArgs::Verify {
                pkg,
                image,
                key_sign,
            }) => {
                assert_eq!(pkg, Path::new("out/firmware.img.tyucert"));
                assert_eq!(image.as_deref(), Some(Path::new("out/firmware.img")));
                assert_eq!(key_sign.as_deref(), Some("k1"));
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn parses_cert_verify_default_image() {
        match parse_cert(&strings(&["verify", "out/firmware.img.tyucert"])) {
            Command::Cert(CertArgs::Verify {
                pkg,
                image: None,
                key_sign: None,
            }) => assert_eq!(pkg, Path::new("out/firmware.img.tyucert")),
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn parses_cert_show_and_diff() {
        match parse_cert(&strings(&["show", "a.tyucert"])) {
            Command::Cert(CertArgs::Show { pkg }) => {
                assert_eq!(pkg, Path::new("a.tyucert"));
            }
            other => panic!("unexpected command: {:?}", other),
        }
        match parse_cert(&strings(&["diff", "a.tyucert", "b.tyucert"])) {
            Command::Cert(CertArgs::Diff { a, b }) => {
                assert_eq!(a, Path::new("a.tyucert"));
                assert_eq!(b, Path::new("b.tyucert"));
            }
            other => panic!("unexpected command: {:?}", other),
        }
    }

    #[test]
    fn cert_parse_errors_are_usage_errors() {
        assert!(matches!(parse_cert(&strings(&["hack"])), Command::Usage));
        assert!(matches!(parse_cert(&strings(&["verify"])), Command::Usage));
        assert!(matches!(
            parse_cert(&strings(&["verify", "a", "b"])),
            Command::Usage
        ));
        assert!(matches!(
            parse_cert(&strings(&["show", "a", "b"])),
            Command::Usage
        ));
        assert!(matches!(
            parse_cert(&strings(&["diff", "a"])),
            Command::Usage
        ));
    }
}
