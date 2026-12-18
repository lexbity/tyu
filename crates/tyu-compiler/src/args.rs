use codegen_core::{EmitMode, FeatureSet, Target};
use hosted::{args::RawArgs, cstr, io};
use semantics::typecheck::ChecksMode;

pub const HELP: &[u8] = b"tyu-compiler (tyu_lang) v0.1.0\n\nUSAGE:\n  tyu-compiler [options] <file.mod|file.def>\n\nOPTIONS:\n  --help, -h                  Print help\n  --emit=ast                  Parse and dump AST (inspection)\n  --emit=ir                   Typecheck and dump IR (inspection)\n  --emit=tc                   Stack-trace typecheck dump (inspection)\n  --emit=asm                  Emit assembly text (inspection only, not assemblable standalone)\n  --emit=obligations          Extract verification obligations and write <Module>.obl.json\n                              (requires --out-dir; no codegen)\n  --emit=obj                  Emit relocatable object file (production output)\n  --write-obl                 Also write <Module>.obl.json beside the object (with --emit=obj)\n  --lib                       Compile as a library (no main required, --emit=obj only)\n  -g                          Enable trap-with-location stubs\n  -I <path>                   Add include path\n  --checks=off|contracts|all|undischarged\n                              Checks insertion mode (default all). 'undischarged'\n                              emits a runtime check only at obligation sites whose\n                              verdict is not discharged/assumed, and requires\n                              --verdicts (else E6402)\n  --verdicts=<path>           Verdicts file (tyu.verdicts/v2) for --checks=undischarged
  --verify-tool=<name>       P6 pass-through: the developer-proof tool requested
                              (lean); recorded in the verdicts echo, not interpreted here
  --verify-policy=proven      P7.3 trust gate (default open-ok): only proof-class or
                              exact-method checked discharges close a site\n  --bind-obl=<path>           P7.3: bind statement hashes against this pre-computed
                              tyu.obl/v2 artifact (the artifact the proofs were
                              certified against) instead of the live lowering\n  --elide-ds-guards           Slice P7: omit the per-push x86 data-stack overflow\n                              guards (C8). A per-image codegen input - tyu forwards\n                              it only when the image-level stack-budget verdict is\n                              discharged (two-pass, --elide-stack-guards); the\n                              __lang_ds_high observability update is kept\n  --allow-raw-casts           Enable raw pointer casts\n  --features=<csv>            Image features to enable (default: all) [concurrency, module-loading]\n  --no-default-features       Start from empty feature set\n  --sysroot=<path>            Sysroot root directory\n  --out-dir=<path>            Output directory (--emit=obj / --emit=obligations)\n  --platform=<dir>            Platform pack directory; the compiled descriptor\n                              at <dir>/platform.desc sources MMIO aperture facts\n  --model-semantics=<id>      P12: the bundle's model-semantics identity\n                              (tyu.model/<bundle>/<ver> or \"unmodeled\"; the\n                              default for a direct run without a bundle)\n  --concurrency=<value>       P15: the bundle\'s concurrency-service modeling\n                              declaration (\"abstract-atomic\" or \"unmodeled\";\n                              the default for a direct run without a bundle)\n  --refinements=<path>        P13: a tyu.refinements/1 context document (the\n                              bundle's device-refinement manifest) - relativizes\n                              the FR-5 statement-binding recompute\n  --target=<triple>           Target triple, required for --emit=obj\n                              Supported: x86_64-unknown-linux-gnu\n                                         x86_64-unknown-none\n                                         armv7m-unknown-none\n                                         riscv32-unknown-none\n                                         wasm32-unknown-unknown\n\n";

/// Validated compiler configuration.
pub struct Config<'a> {
    pub emit: EmitMode,
    pub target: Option<Target>,
    pub debug_trap_loc: bool,
    pub checks: ChecksMode,
    pub allow_raw_casts: bool,
    pub unsafe_allow_5031: bool,
    pub is_lib: bool,
    /// With `--emit=obj`, additionally write `<Module>.obl.json` (slice P2
    /// opt-in; the default fast path is byte-identical to pre-P2 behavior).
    pub write_obl: bool,
    pub input: &'a [u8],
    pub include_dirs: [&'a [u8]; 8],
    pub include_len: usize,
    pub sysroot: Option<&'a [u8]>,
    pub out_dir: Option<&'a [u8]>,
    pub features: FeatureSet,
    /// Platform pack directory (advisory in P3; arms in P4). tyu-compiler reads the
    /// compiled descriptor `<dir>/platform.desc` to source MMIO aperture facts.
    pub platform_dir: Option<&'a [u8]>,
    /// P12.1 (§6.7/§Q3): `--model-semantics=<id>` — the bundle's
    /// model-semantics identity, forwarded by `tyu build` from the resolved
    /// pack's `[model]` section. It stamps the `(triple, model_semantics)`
    /// identity of the obligation artifact and the verdicts echo. `None`
    /// (direct tyu-compiler runs without a bundle) keeps the §Q15 honest default:
    /// `unmodeled`.
    pub model_semantics: Option<&'a [u8]>,
    /// P15.1 (§Q14): `--concurrency=<value>` — the bundle's concurrency-
    /// service modeling declaration (`abstract-atomic` | `unmodeled`),
    /// forwarded by `tyu build` from the resolved pack's
    /// `[model] concurrency`. It stamps the statement relativism's
    /// concurrency dimension on the obligation artifact and the verdicts
    /// echo. `None` keeps the §Q14 honest default: `unmodeled`.
    pub concurrency: Option<&'a [u8]>,
    /// P4: `--verdicts=<path>` — a `tyu.verdicts/v2` file consumed under
    /// `--checks=undischarged` (E6402 when that mode lacks one).
    pub verdicts: Option<&'a [u8]>,
    /// PLAN-VERIFY-3 P13.1: `--refinements=<path>` — a `tyu.refinements/1`
    /// context document (the bundle's `[refinements]` device-refinement
    /// manifest). It relativizes the FR-5 statement-binding recompute: a
    /// statement certified under a refinement binds only when the consuming
    /// build's context carries it (the `(triple, model_semantics,
    /// refinement)` identity, §Q3/P13.1). `None` ⇒ the §Q13
    /// nondeterministic-read default (refinement-free binding).
    pub refinements: Option<&'a [u8]>,
    /// Slice P7: `--elide-ds-guards` — a per-image codegen input that omits
    /// the per-push x86 data-stack guards (C8). Deliberately independent of
    /// `--checks` (Q5: the image-level stack-budget verdict is a per-image
    /// fact no per-site verdict map can express). tyu forwards it only from
    /// its two-pass elision proof.
    pub elide_ds_guards: bool,
    /// PLAN-VERIFY-3 P6.2: `--verify-tool=<name>` — a pass-through recording
    /// the developer-proof tool the build requested (`lean` today). tyu-compiler is
    /// tool-agnostic: it consumes verdicts; the flag only rides the echo so
    /// the report's provenance names the requested tool. Never validated
    /// against a closed set here (the driver owns that surface).
    pub verify_tool: Option<&'a [u8]>,
    /// PLAN-VERIFY-3 P7.3: `--verify-policy=proven` — the trust gate over
    /// verdict consumption (§Q12): under `proven`, only `proof`-class or
    /// exact-method `checked` discharges close a site; interval-alone and
    /// assumed stay open (checks retained). `None`/absent ⇒ legacy open-ok
    /// consumption.
    pub verify_policy_proven: bool,
    /// PLAN-VERIFY-3 P7.3 (FR-5): `--bind-obl=<path>` — a pre-computed
    /// `tyu.obl/v2` artifact the statement binding recomputes against instead
    /// of the live lowering. In the developer-proof pipeline the proofs are
    /// certified against the pass-1 (`--emit=obligations`) artifacts; pass-2
    /// codegen's live word IR is verdict-dependent (elided checks) and would
    /// stale-everything otherwise (E6421). `None` ⇒ bind against the live
    /// context (single-pass behavior, unchanged).
    pub bind_obl: Option<&'a [u8]>,
}

// `large_enum_variant`: `Ok(Config)` dwarfs `Help`/`Error(i32)`, but boxing the
// config would heap-allocate on the no_std startup path for no behavioral gain.
#[allow(clippy::large_enum_variant)]
pub enum ParseResult<'a> {
    Ok(Config<'a>),
    Help,
    Error(i32),
}

/// Print a diagnostic error to stderr.
fn emit_error(code: u32, msg: &[u8]) {
    let _ = io::stderr(b"error[E");
    let mut buf = [0u8; 12];
    let mut n = 0usize;
    let mut v = code;
    while v > 0 && n < buf.len() {
        buf[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
    }
    buf[..n].reverse();
    let _ = io::stderr(&buf[..n]);
    let _ = io::stderr(b"]: ");
    let _ = io::stderr(msg);
    let _ = io::stderr(b"\n");
}

fn maybe_emit_error(emit_diagnostics: bool, code: u32, msg: &[u8]) {
    if emit_diagnostics {
        emit_error(code, msg);
    }
}

/// Parse arguments from a slice of byte slices.
/// Returns `(result, saw_help_flag)`.
fn parse_args_from_iter<'a>(args: &[&'a [u8]], emit_diagnostics: bool) -> (ParseResult<'a>, bool) {
    let mut saw_help = false;
    let mut emit_ast = false;
    let mut emit_ir = false;
    let mut emit_asm = false;
    let mut emit_obj = false;
    let mut emit_obl = false;
    let mut emit_tc = false;
    let mut debug_trap_loc = false;
    let mut checks = ChecksMode::All;
    let mut allow_raw_casts = false;
    let mut unsafe_allow_5031 = false;
    let mut is_lib = false;
    let mut write_obl = false;
    let mut input: Option<&[u8]> = None;
    let mut include_dirs: [&[u8]; 8] = [&[]; 8];
    let mut include_len = 0usize;
    let mut sysroot: Option<&[u8]> = None;
    let mut out_dir: Option<&[u8]> = None;
    let mut target: Option<Target> = None;
    let mut platform_dir: Option<&[u8]> = None;
    let mut model_semantics: Option<&[u8]> = None;
    let mut concurrency: Option<&[u8]> = None;
    let mut verdicts: Option<&[u8]> = None;
    let mut refinements: Option<&[u8]> = None;
    let mut elide_ds_guards = false;
    let mut verify_tool: Option<&[u8]> = None;
    let mut verify_policy_proven = false;
    let mut bind_obl: Option<&[u8]> = None;
    let mut features = FeatureSet::all();
    let mut no_default_features = false;

    let mut i = 1usize;
    while i < args.len() {
        let a = args[i];
        if a == b"--help" || a == b"-h" {
            saw_help = true;
            i += 1;
            continue;
        }
        if a == b"--emit=ast" {
            emit_ast = true;
            i += 1;
            continue;
        }
        if a == b"--emit=ir" {
            emit_ir = true;
            i += 1;
            continue;
        }
        if a == b"--emit=tc" {
            emit_tc = true;
            i += 1;
            continue;
        }
        if a == b"--emit=asm" {
            emit_asm = true;
            i += 1;
            continue;
        }
        if a == b"--emit=obligations" {
            emit_obl = true;
            i += 1;
            continue;
        }
        if a == b"--emit=obj" {
            emit_obj = true;
            i += 1;
            continue;
        }
        if a == b"--write-obl" {
            write_obl = true;
            i += 1;
            continue;
        }
        if a.starts_with(b"--checks=") {
            checks = match &a[b"--checks=".len()..] {
                b"off" => ChecksMode::Off,
                b"contracts" => ChecksMode::Contracts,
                b"all" => ChecksMode::All,
                b"undischarged" => ChecksMode::Undischarged,
                _ => {
                    maybe_emit_error(emit_diagnostics, 1006, b"invalid --checks value");
                    return (ParseResult::Error(2), true);
                }
            };
            i += 1;
            continue;
        }
        if a.starts_with(b"--verdicts=") {
            verdicts = Some(&a[b"--verdicts=".len()..]);
            i += 1;
            continue;
        }
        if a.starts_with(b"--verify-tool=") {
            verify_tool = Some(&a[b"--verify-tool=".len()..]);
            i += 1;
            continue;
        }
        if a.starts_with(b"--verify-policy=") {
            let v = &a[b"--verify-policy=".len()..];
            verify_policy_proven = v == b"proven";
            if v != b"open-ok" && v != b"proven" {
                maybe_emit_error(
                    emit_diagnostics,
                    1006,
                    b"invalid --verify-policy value (open-ok|proven)",
                );
                return (ParseResult::Error(2), true);
            }
            i += 1;
            continue;
        }
        if a.starts_with(b"--bind-obl=") {
            bind_obl = Some(&a[b"--bind-obl=".len()..]);
            i += 1;
            continue;
        }
        if a == b"--elide-ds-guards" {
            elide_ds_guards = true;
            i += 1;
            continue;
        }
        if a == b"--allow-raw-casts" {
            allow_raw_casts = true;
            i += 1;
            continue;
        }
        if a == b"--unsafe-allow-5031" {
            unsafe_allow_5031 = true;
            i += 1;
            continue;
        }
        if a == b"--lib" {
            is_lib = true;
            i += 1;
            continue;
        }
        if a == b"-g" {
            debug_trap_loc = true;
            i += 1;
            continue;
        }
        if a == b"--no-default-features" {
            no_default_features = true;
            features = FeatureSet::empty();
            i += 1;
            continue;
        }
        if a.starts_with(b"--features=") {
            let csv = &a[b"--features=".len()..];
            let base = if no_default_features {
                FeatureSet::empty()
            } else {
                FeatureSet::all()
            };
            if csv.is_empty() {
                features = base;
            } else {
                let mut set = base;
                for chunk in csv.split(|&b| b == b',') {
                    let s = core::str::from_utf8(chunk).unwrap_or("");
                    match codegen_core::Feature::parse(s) {
                        Some(f) => set = set.with(f),
                        None => {
                            maybe_emit_error(emit_diagnostics, 1007, b"unknown --features value");
                            return (ParseResult::Error(2), true);
                        }
                    }
                }
                features = set;
            }
            i += 1;
            continue;
        }
        if a.starts_with(b"--sysroot=") {
            sysroot = Some(&a[b"--sysroot=".len()..]);
            i += 1;
            continue;
        }
        if a.starts_with(b"--out-dir=") {
            out_dir = Some(&a[b"--out-dir=".len()..]);
            i += 1;
            continue;
        }
        if a.starts_with(b"--platform=") {
            platform_dir = Some(&a[b"--platform=".len()..]);
            i += 1;
            continue;
        }
        if a.starts_with(b"--model-semantics=") {
            let v = &a[b"--model-semantics=".len()..];
            if v.is_empty() {
                maybe_emit_error(
                    emit_diagnostics,
                    1006,
                    b"--model-semantics requires a non-empty id",
                );
                return (ParseResult::Error(2), true);
            }
            // P12 finding 5: the model id must be a valid UTF-8 string — it
            // is the `(target, model)` identity stamped verbatim into every
            // evidence-chain surface; a lossy conversion would manufacture a
            // different id than the operator passed (fail closed instead).
            if core::str::from_utf8(v).is_err() {
                maybe_emit_error(
                    emit_diagnostics,
                    1006,
                    b"--model-semantics must be a valid UTF-8 string",
                );
                return (ParseResult::Error(2), true);
            }
            model_semantics = Some(v);
            i += 1;
            continue;
        }
        if a.starts_with(b"--refinements=") {
            let v = &a[b"--refinements=".len()..];
            if v.is_empty() {
                maybe_emit_error(
                    emit_diagnostics,
                    1006,
                    b"--refinements requires a file path",
                );
                return (ParseResult::Error(2), true);
            }
            refinements = Some(v);
            i += 1;
            continue;
        }
        if a.starts_with(b"--concurrency=") {
            let v = &a[b"--concurrency=".len()..];
            if v.is_empty() || (v != b"unmodeled" && v != b"abstract-atomic") {
                maybe_emit_error(
                    emit_diagnostics,
                    1006,
                    b"--concurrency must be one of: unmodeled, abstract-atomic",
                );
                return (ParseResult::Error(2), true);
            }
            concurrency = Some(v);
            i += 1;
            continue;
        }
        if a.starts_with(b"--target=") {
            let triple = &a[b"--target=".len()..];
            target = match Target::parse(triple) {
                Some(t) => Some(t),
                None => {
                    maybe_emit_error(
                        emit_diagnostics,
                        1019,
                        b"unknown target triple (see --help for supported targets)",
                    );
                    return (ParseResult::Error(2), true);
                }
            };
            i += 1;
            continue;
        }
        if a == b"-I" {
            if let Some(p) = args.get(i + 1) {
                if include_len < include_dirs.len() {
                    include_dirs[include_len] = p;
                    include_len += 1;
                }
                i += 2;
                continue;
            } else {
                maybe_emit_error(emit_diagnostics, 1004, b"missing argument after -I");
                return (ParseResult::Error(2), true);
            }
        }
        if a.starts_with(b"--") {
            maybe_emit_error(emit_diagnostics, 1008, b"unknown flag");
            return (ParseResult::Error(2), true);
        }
        if a.starts_with(b"-") {
            i += 1;
            continue;
        }
        if input.is_none() {
            input = Some(a);
        }
        i += 1;
    }

    if saw_help || args.len() <= 1 {
        if !saw_help {
            maybe_emit_error(emit_diagnostics, 1002, b"missing input file");
        }
        return (
            if saw_help {
                ParseResult::Help
            } else {
                ParseResult::Error(2)
            },
            saw_help,
        );
    }

    let emit_count = (emit_ast as u8)
        + (emit_ir as u8)
        + (emit_asm as u8)
        + (emit_obj as u8)
        + (emit_tc as u8)
        + (emit_obl as u8);
    if emit_count > 1 {
        maybe_emit_error(emit_diagnostics, 1005, b"choose a single --emit=...");
        return (ParseResult::Error(2), false);
    }
    if emit_count == 0 {
        maybe_emit_error(
            emit_diagnostics,
            1001,
            b"use --emit=ast, --emit=ir, --emit=asm, --emit=tc, --emit=obligations, or --emit=obj",
        );
        return (ParseResult::Error(2), false);
    }

    let emit = if emit_ast {
        EmitMode::Ast
    } else if emit_ir {
        EmitMode::Ir
    } else if emit_tc {
        EmitMode::StackCheck
    } else if emit_obl {
        EmitMode::Obligations
    } else if emit_obj {
        EmitMode::Obj
    } else {
        EmitMode::Asm
    };

    if emit == EmitMode::Obj && target.is_none() {
        maybe_emit_error(
            emit_diagnostics,
            1020,
            b"--emit=obj requires --target=<triple>",
        );
        return (ParseResult::Error(2), false);
    }

    // P4/§6.2: `undischarged` (emit only at open sites) is accepted only with
    // a verdicts file — without one there is no discharge authority, and
    // emitting nothing would be sending every obligation to open (E6402,
    // fail-closed).
    if checks == ChecksMode::Undischarged && verdicts.is_none() {
        maybe_emit_error(
            emit_diagnostics,
            6402,
            b"--checks=undischarged requires --verdicts=<file>",
        );
        return (ParseResult::Error(2), false);
    }

    let Some(input_path) = input else {
        maybe_emit_error(emit_diagnostics, 1002, b"missing input file");
        return (ParseResult::Error(2), false);
    };

    (
        ParseResult::Ok(Config {
            emit,
            target,
            debug_trap_loc,
            checks,
            allow_raw_casts,
            unsafe_allow_5031,
            is_lib,
            write_obl,
            input: input_path,
            include_dirs,
            include_len,
            sysroot,
            out_dir,
            features,
            platform_dir,
            model_semantics,
            concurrency,
            verdicts,
            refinements,
            elide_ds_guards,
            verify_tool,
            verify_policy_proven,
            bind_obl,
        }),
        false,
    )
}

/// # Safety
/// `argc`/`argv` must describe a valid C command-line argument array: `argc`
/// pointers at `argv`, each pointing to a NUL-terminated string valid for the
/// program's lifetime.
pub unsafe fn parse_args<'a>(
    argc: isize,
    argv: *const *const hosted::c::c_char,
) -> ParseResult<'a> {
    let args = unsafe { RawArgs::new(argc, argv) };
    let mut slices: [&[u8]; 256] = [&[]; 256];
    let mut count = 0usize;
    for i in 0..args.len() {
        if count >= slices.len() {
            break;
        }
        let a = args.get(i).expect("i < args.len() by loop guard");
        slices[count] = unsafe { cstr::as_bytes(a) };
        count += 1;
    }
    let (result, saw_help) = parse_args_from_iter(&slices[..count], true);
    // Print help if --help was given OR if no actionable args (just the program name).
    if saw_help || count <= 1 {
        let _ = io::stdout(HELP);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok<'a>(args: &[&'a [u8]]) -> Config<'a> {
        match parse_args_from_iter(args, false).0 {
            ParseResult::Ok(c) => c,
            ParseResult::Help => panic!("expected Ok, got Help"),
            ParseResult::Error(c) => panic!("expected Ok, got Error({})", c),
        }
    }

    fn err_code(args: &[&[u8]]) -> i32 {
        match parse_args_from_iter(args, false).0 {
            ParseResult::Ok(_) => panic!("expected error"),
            ParseResult::Help => panic!("expected error, got Help"),
            ParseResult::Error(c) => c,
        }
    }

    fn is_help(args: &[&[u8]]) -> bool {
        matches!(parse_args_from_iter(args, false).0, ParseResult::Help)
    }

    #[test]
    fn minimal_input() {
        let cfg = ok(&[b"tyu-compiler", b"--emit=asm", b"input.mod"]);
        assert_eq!(cfg.emit, EmitMode::Asm);
        assert_eq!(cfg.input, b"input.mod");
    }

    #[test]
    fn help_flag() {
        assert!(is_help(&[b"tyu-compiler", b"--help"]));
        assert!(is_help(&[b"tyu-compiler", b"-h"]));
        assert!(HELP
            .windows(b"wasm32-unknown-unknown".len())
            .any(|s| s == b"wasm32-unknown-unknown"));
    }

    #[test]
    fn emit_ast() {
        assert_eq!(
            ok(&[b"tyu-compiler", b"--emit=ast", b"x.mod"]).emit,
            EmitMode::Ast
        );
    }

    #[test]
    fn emit_ir() {
        assert_eq!(
            ok(&[b"tyu-compiler", b"--emit=ir", b"x.mod"]).emit,
            EmitMode::Ir
        );
    }

    #[test]
    fn emit_tc() {
        assert_eq!(
            ok(&[b"tyu-compiler", b"--emit=tc", b"x.mod"]).emit,
            EmitMode::StackCheck
        );
    }

    #[test]
    fn emit_obj() {
        let cfg = ok(&[
            b"tyu-compiler",
            b"--emit=obj",
            b"--target=x86_64-unknown-linux-gnu",
            b"x.mod",
        ]);
        assert_eq!(cfg.emit, EmitMode::Obj);
        assert_eq!(cfg.target, Some(Target::X86_64UnknownLinuxGnu));
    }

    #[test]
    fn emit_obj_requires_target() {
        assert_eq!(err_code(&[b"tyu-compiler", b"--emit=obj", b"x.mod"]), 2);
    }

    #[test]
    fn emit_obligations() {
        let cfg = ok(&[b"tyu-compiler", b"--emit=obligations", b"x.mod"]);
        assert_eq!(cfg.emit, EmitMode::Obligations);
        assert!(!cfg.write_obl);
    }

    #[test]
    fn emit_obligations_does_not_require_target() {
        // Extraction is a compiler inspection artifact: no codegen, no target.
        let cfg = ok(&[b"tyu-compiler", b"--emit=obligations", b"x.mod"]);
        assert_eq!(cfg.emit, EmitMode::Obligations);
        assert_eq!(cfg.target, None);
    }

    #[test]
    fn write_obl_flag() {
        let cfg = ok(&[
            b"tyu-compiler",
            b"--emit=obj",
            b"--target=x86_64-unknown-linux-gnu",
            b"--write-obl",
            b"x.mod",
        ]);
        assert_eq!(cfg.emit, EmitMode::Obj);
        assert!(cfg.write_obl);
    }

    #[test]
    fn multiple_emit_includes_obligations() {
        assert_eq!(
            err_code(&[
                b"tyu-compiler",
                b"--emit=ast",
                b"--emit=obligations",
                b"x.mod"
            ]),
            2
        );
    }

    #[test]
    fn emit_obj_requires_target_with_lib() {
        assert_eq!(
            err_code(&[b"tyu-compiler", b"--emit=obj", b"--lib", b"x.mod"]),
            2
        );
    }

    #[test]
    fn multiple_emit_is_error() {
        assert_eq!(
            err_code(&[b"tyu-compiler", b"--emit=ast", b"--emit=ir", b"x.mod"]),
            2
        );
    }

    #[test]
    fn no_emit_is_error() {
        assert_eq!(err_code(&[b"tyu-compiler", b"x.mod"]), 2);
    }

    #[test]
    fn include_path() {
        let cfg = ok(&[
            b"tyu-compiler",
            b"-I",
            b"/some/path",
            b"--emit=ast",
            b"x.mod",
        ]);
        assert_eq!(cfg.include_len, 1);
        assert_eq!(cfg.include_dirs[0], b"/some/path");
    }

    #[test]
    fn missing_i_arg() {
        assert_eq!(
            err_code(&[b"tyu-compiler", b"-I", b"--emit=ast", b"x.mod"]),
            2
        );
    }

    #[test]
    fn checks_modes() {
        let c = ok(&[b"tyu-compiler", b"--checks=off", b"--emit=ast", b"x.mod"]);
        assert_eq!(c.checks, ChecksMode::Off);
        let c = ok(&[
            b"tyu-compiler",
            b"--checks=contracts",
            b"--emit=ast",
            b"x.mod",
        ]);
        assert_eq!(c.checks, ChecksMode::Contracts);
        let c = ok(&[b"tyu-compiler", b"--checks=all", b"--emit=ast", b"x.mod"]);
        assert_eq!(c.checks, ChecksMode::All);
    }

    #[test]
    fn checks_undischarged_requires_verdicts() {
        // Gate (P4, E6402): undischarged without --verdicts is a hard error.
        assert_eq!(
            err_code(&[
                b"tyu-compiler",
                b"--checks=undischarged",
                b"--emit=obj",
                b"--target=x86_64-unknown-linux-gnu",
                b"x.mod"
            ]),
            2
        );
        let c = ok(&[
            b"tyu-compiler",
            b"--checks=undischarged",
            b"--verdicts=v.json",
            b"--emit=obj",
            b"--target=x86_64-unknown-linux-gnu",
            b"x.mod",
        ]);
        assert_eq!(c.checks, ChecksMode::Undischarged);
        assert_eq!(c.verdicts, Some(&b"v.json"[..]));
    }

    #[test]
    fn verdicts_flag_stored() {
        let c = ok(&[
            b"tyu-compiler",
            b"--verdicts=/tmp/v.json",
            b"--emit=ast",
            b"x.mod",
        ]);
        assert_eq!(c.verdicts, Some(&b"/tmp/v.json"[..]));
        let c = ok(&[b"tyu-compiler", b"--emit=ast", b"x.mod"]);
        assert_eq!(c.verdicts, None);
    }

    #[test]
    fn elide_ds_guards_flag() {
        let c = ok(&[
            b"tyu-compiler",
            b"--elide-ds-guards",
            b"--emit=ast",
            b"x.mod",
        ]);
        assert!(c.elide_ds_guards);
        let c = ok(&[b"tyu-compiler", b"--emit=ast", b"x.mod"]);
        assert!(!c.elide_ds_guards);
    }

    #[test]
    fn invalid_checks_value() {
        assert_eq!(
            err_code(&[b"tyu-compiler", b"--checks=bogus", b"--emit=ast", b"x.mod"]),
            2
        );
    }

    #[test]
    fn lib_flag() {
        assert!(ok(&[b"tyu-compiler", b"--lib", b"--emit=ast", b"x.mod"]).is_lib);
    }

    #[test]
    fn debug_trap_flag() {
        assert!(ok(&[b"tyu-compiler", b"-g", b"--emit=ast", b"x.mod"]).debug_trap_loc);
    }

    #[test]
    fn sysroot() {
        let cfg = ok(&[b"tyu-compiler", b"--sysroot=/x", b"--emit=ast", b"x.mod"]);
        assert_eq!(cfg.sysroot, Some(&b"/x"[..]));
    }

    #[test]
    fn out_dir() {
        let cfg = ok(&[
            b"tyu-compiler",
            b"--out-dir=/tmp",
            b"--emit=obj",
            b"--target=x86_64-unknown-linux-gnu",
            b"x.mod",
        ]);
        assert_eq!(cfg.out_dir, Some(&b"/tmp"[..]));
    }

    #[test]
    fn platform_dir() {
        let cfg = ok(&[
            b"tyu-compiler",
            b"--platform=platforms/rp2350",
            b"--emit=obj",
            b"--target=x86_64-unknown-none",
            b"x.mod",
        ]);
        assert_eq!(cfg.platform_dir, Some(&b"platforms/rp2350"[..]));
        let cfg2 = ok(&[b"tyu-compiler", b"--emit=asm", b"x.mod"]);
        assert_eq!(cfg2.platform_dir, None);
    }

    #[test]
    fn unknown_target() {
        assert_eq!(
            err_code(&[
                b"tyu-compiler",
                b"--emit=obj",
                b"--target=unknown-cpu",
                b"x.mod"
            ]),
            2
        );
    }

    #[test]
    fn no_input_file() {
        assert_eq!(err_code(&[b"tyu-compiler", b"--emit=ast"]), 2);
    }

    #[test]
    fn allow_raw_casts() {
        assert!(
            ok(&[
                b"tyu-compiler",
                b"--allow-raw-casts",
                b"--emit=ast",
                b"x.mod"
            ])
            .allow_raw_casts
        );
    }

    #[test]
    fn unknown_long_flag_is_rejected() {
        assert_eq!(
            err_code(&[b"tyu-compiler", b"--bogus-flag", b"--emit=ast", b"x.mod"]),
            2
        );
    }

    #[test]
    fn features_default_all() {
        let cfg = ok(&[b"tyu-compiler", b"--emit=ast", b"x.mod"]);
        assert!(cfg.features.contains(codegen_core::Feature::Concurrency));
        assert!(cfg.features.contains(codegen_core::Feature::ModuleLoading));
    }

    #[test]
    fn features_parse_csv() {
        let cfg = ok(&[
            b"tyu-compiler",
            b"--no-default-features",
            b"--features=concurrency",
            b"--emit=ast",
            b"x.mod",
        ]);
        assert!(cfg.features.contains(codegen_core::Feature::Concurrency));
        assert!(!cfg.features.contains(codegen_core::Feature::ModuleLoading));
    }

    #[test]
    fn features_multiple_csv() {
        let cfg = ok(&[
            b"tyu-compiler",
            b"--features=concurrency,module-loading",
            b"--emit=ast",
            b"x.mod",
        ]);
        assert!(cfg.features.contains(codegen_core::Feature::Concurrency));
        assert!(cfg.features.contains(codegen_core::Feature::ModuleLoading));
    }

    #[test]
    fn features_no_default() {
        let cfg = ok(&[
            b"tyu-compiler",
            b"--no-default-features",
            b"--features=concurrency",
            b"--emit=ast",
            b"x.mod",
        ]);
        assert!(cfg.features.contains(codegen_core::Feature::Concurrency));
        assert!(!cfg.features.contains(codegen_core::Feature::ModuleLoading));
    }

    #[test]
    fn features_no_default_empty() {
        let cfg = ok(&[
            b"tyu-compiler",
            b"--no-default-features",
            b"--emit=ast",
            b"x.mod",
        ]);
        assert!(!cfg.features.contains(codegen_core::Feature::Concurrency));
        assert!(!cfg.features.contains(codegen_core::Feature::ModuleLoading));
    }

    #[test]
    fn features_unknown_value_errs() {
        let code = err_code(&[
            b"tyu-compiler",
            b"--features=bogus",
            b"--emit=ast",
            b"x.mod",
        ]);
        assert_eq!(code, 2);
    }

    #[test]
    fn model_semantics_parses_and_is_utf8_checked() {
        // Well-formed id.
        let cfg = ok(&[
            b"tyu-compiler",
            b"--emit=ast",
            b"--model-semantics=tyu.model/demo/1",
            b"x.mod",
        ]);
        assert_eq!(cfg.model_semantics, Some(&b"tyu.model/demo/1"[..]));
        // The §Q15 literal.
        let cfg = ok(&[
            b"tyu-compiler",
            b"--emit=ast",
            b"--model-semantics=unmodeled",
            b"x.mod",
        ]);
        assert_eq!(cfg.model_semantics, Some(&b"unmodeled"[..]));
        // Empty id → error.
        assert_eq!(
            err_code(&[
                b"tyu-compiler",
                b"--emit=ast",
                b"--model-semantics=",
                b"x.mod"
            ]),
            2
        );
        // Non-UTF8 id → error (the id is stamped verbatim into the evidence
        // chain; a lossy conversion would manufacture a different id).
        assert_eq!(
            err_code(&[
                b"tyu-compiler",
                b"--emit=ast",
                b"--model-semantics=\xFF\xFEid",
                b"x.mod"
            ]),
            2
        );
    }

    #[test]
    fn help_mentions_model_semantics() {
        let text = core::str::from_utf8(HELP).expect("help is UTF-8");
        assert!(
            text.contains("--model-semantics"),
            "help must document --model-semantics"
        );
    }
}
