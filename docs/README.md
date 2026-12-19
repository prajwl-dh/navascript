# NavaScript — Complete Reference & Status

TypeScript-compatible language compiling to native macOS ARM64 executables
(no Node.js at runtime). Version 0.1.0. This is the project's only
document: language status, architecture, runtime, build/test, measured
compatibility, decisions, and roadmap.

**Headline status:** Rust compiler complete through Phase 8.1 plus the
pre-bootstrap spec sweep (ADR-0039/0040/0041). Self-hosting: lexer ported,
parser next. Bootstrap (Phase 10) and production (Phase 11) not started.

## Build & run

```bash
cargo build --workspace
cargo test --workspace
target/debug/navascript build examples/fibonacci.ns -o fibonacci && ./fibonacci  # 55
```

CLI (`navascript build FILE.ns`): `-o PATH`, `--release` (IR passes +
`opt` O3 + `llc` O3 + `clang` O2), `--no-opt` (benchmark baseline),
`--emit-ir`. Debug = IR fold/DCE + `llc -O0`. Toolchain: macOS 27.3 arm64,
Rust 1.100.1 (Homebrew, no rustup), LLVM 23.1.7 at `/opt/homebrew/opt/llvm`
(override: `LLVM_SYS_231_PREFIX`), Apple clang 21, Python 3.14.6,
Node 26.15.0 + tsc 7.0.2 (corpus only). CMake/Ninja installed, not required.
Native tests skip cleanly without the LLVM toolchain.

## Compiler pipeline

| Crate | Status |
|---|---|
| lexer | Full — tokens with byte spans; Unicode identifiers; template mode |
| parser | Full — recovery, depth cap, top-level statements, switch, async arrows |
| ast | Full — dependency-free leaf (Program/Item/Span) |
| symbol | Full — scopes, shadowing, per-file SourceMap attribution |
| semantic | Empty placeholder by design (ADR-0010); work lives in typechecker |
| typechecker | Full* — inference, generics, unions, narrowing, classes, overloads (*partials below) |
| ir | Full — lowering, verifier, textual printer; stack slots (ADR-0013) |
| optimizer | Full — fold/DCE/inline/escape behind `optimize` seam, re-verified |
| codegen | Full — textual LLVM IR; no LLVM bindings (ADR-0004) |
| driver | Full — CLI, module loading, llc/clang orchestration, host triple |

Pipeline: `.ns` → lex → parse → check → IR → optimize → LLVM IR → object →
link. Front end never depends on LLVM. Tests live only in `tests/` (ADR-0012),
each target registered in `compiler/driver/Cargo.toml`.

## Language status

**Fully implemented:** variables/functions/returns; closures and first-class
function values; recursion; `if/else`; `while/do/for/for-of` (arrays,
strings); `break/continue`; `switch` (fallthrough, exhaustive-return
analysis); ternary; compound assignment, `++`/`--`, `**`; template literals;
optional chaining incl. nullable receivers; optional calls; classes
(inheritance, `this`/`super`, field initializers, static dispatch);
generics (functions/interfaces, monomorphized); function overloads;
unions/intersections with null narrowing; structural typing; optional
properties; modules (relative/extensionless imports, validated exports);
same-function `try/catch/finally` incl. unannotated/omitted catch bindings;
synchronous `async/await`, async arrows, `Promise.resolve` (flattening),
`.then`, `.catch`; `null` incl. bare inferred; `undefined` (distinct type,
tag-6 boxing); `typeof` operator; hex/binary/octal and `_` separators;
`\x`/`\u` escapes; block/line comments; reserved-word property names.

**Partial (works, documented limits):**

| Item | Limit |
|---|---|
| bigint | i64 only; `+ - *` wrap, div/mod/pow checked; prints without `n` suffix |
| any / mixed unions | Explicit `to_any_*`/`as_*` boxing only; no coercion or tag narrowing |
| exceptions | Same-function only; runtime errors fatal, not catchable |
| async/promises | Synchronous values; no suspension, event loop, rejection, `Promise.all`; async methods diagnosed |
| arrows | Parameters must be annotated |
| modules | One module-wide namespace; no `.d.ts`/package resolution |
| generics | No generic aliases, constraints, or method overloads |

**Not implemented:** decorators; conditional/mapped types; JSX; `eval`
(by design); virtual dispatch; cross-function exception unwinding;
general iterables (`for-of` is arrays/strings only); per-file name scoping;
arbitrary-precision bigint; `Array.prototype` extras (sort-with-comparator,
splice, fill); `Date` beyond `now()`; `RegExp`; Node.js APIs beyond the
documented subset. Unsupported constructs are diagnosed, never miscompiled.

## Runtime & standard library

- **GC (ADR-0036):** precise non-moving mark-sweep, typed layouts (raw /
  array / object / box kinds), root frames from compiled code, pointer-map
  membership validation, free-list recycling with coalescing, automatic
  collection at `max(8 MiB, 2 × live)` plus explicit `collect()`/`live_bytes()`.
  Not generational/compacting; no weak refs or finalizers.
- **Safety valves:** stack-pointer guard vs `RLIMIT_STACK` floor →
  `navascript: stack overflow`, exit 1 (ADR-0038); OOM → `out of memory`,
  exit 1. Programs run unsandboxed with caller privileges.
- **Strings** (byte-oriented, NUL-terminated): literals/concat/length/index/
  equality + `toUpperCase`/`toLowerCase` (ASCII), `trim*`, `includes`,
  `startsWith`, `endsWith`, `indexOf`, `slice`, `substring`, `repeat`,
  `padStart`/`padEnd`, `split`, `replace`/`replaceAll`, `charAt`, `concat`.
- **Arrays/objects:** typed slots, bounds-checked; `includes`, `indexOf`,
  `join`, `slice`, `concat`, `push`/`reverse` (**new arrays** — documented
  divergence), `at`, `map`/`filter`/`forEach`/`some`/`every`/`find`/`reduce`
  (element-only callbacks, required reduce initial, O(n²) accumulation).
- **Object/JSON:** `Object.keys/values/entries` (sorted layout order),
  `Object.assign` (non-mutating, overlapping fields), `JSON.stringify`
  (compact, circular = fatal), `JSON.parse` → `any` boxes (tags 7/8 for
  containers; syntax errors fatal).
- **Math:** `max`/`min` (variadic, NaN-propagating), `abs`, `floor`, `ceil`,
  `round` (half toward +∞), `sqrt`, `pow`, `random` ([0,1)).
- **Globals:** `parseInt`, `parseFloat`, `isNaN`, `isFinite`,
  `Number`/`String`/`Boolean` conversions, `typeof`, `Array.isArray`
  (false for parsed-JSON containers), `String.fromCharCode`/`fromCodePoint`,
  `Date.now`, `range`, `assert`, `sleep`, `exit`, `get_env`, `console.log`
  (all value types; JS number formatting) and `console.error` (stderr).
- **I/O builtins:** `read_file`, `write_file`, `get_argv`, `str_slice`,
  `str_index_of`, `str_char_code_at`, `str_compare`, `char_class` (Unicode
  flags 1/2/4), `array_push_number/string`.

## Compatibility (measured: `scripts/compat.py`, corpus in `tests/compatibility/corpus/`)

39 cases: 30 executed — 26 match Node output exactly, 4 pinned divergences —
and 9 declared skips. Regenerate anytime with `python3 scripts/compat.py`
(writes `target/generated/COMPATIBILITY_REPORT.md`).

| `arithmetic` | match | pass |
| `array_methods` | match | pass |
| `arrays_objects` | match | pass |
| `async_arrows` | match | pass |
| `async_await` | match | pass |
| `bigint_log` | differ | pass |
| `catch_bindings` | match | pass |
| `class_field_initializers` | match | pass |
| `classes` | match | pass |
| `closures` | match | pass |
| `conditional_types` | skip | skip |
| `control_flow` | match | pass |
| `cross_function_exceptions` | skip | skip |
| `d_ts_resolution` | skip | skip |
| `decorators` | skip | skip |
| `exceptions` | match | pass |
| `float_format` | match | pass |
| `functions_inference` | match | pass |
| `general_iterables` | skip | skip |
| `generics` | match | pass |
| `json` | match | pass |
| `jsx` | skip | skip |
| `lib_dt` | skip | skip |
| `modules` | match | pass |
| `node_interop` | differ | pass |
| `object_log` | differ | pass |
| `optional_nullable` | match | pass |
| `overloads` | match | pass |
| `per_file_namespaces` | skip | skip |
| `promise_methods` | match | pass |
| `stdlib_math` | match | pass |
| `string_methods` | match | pass |
| `strings` | match | pass |
| `structural_types` | match | pass |
| `switch` | match | pass |
| `template_literals` | match | pass |
| `type_error` | differ | pass |
| `typeof_conversions` | match | pass |
| `virtual_dispatch` | skip | skip |

Pinned divergences: `bigint_log` (Node prints `1n`, we print `1`),
`object_log` (Node pretty-prints `{ a: 1 }`, we print compact `{a: 1}`),
`node_interop` (`require` diagnosed — no Node runtime by design),
`type_error` (tsc emits despite errors; we fail the build).

## Benchmarks (`scripts/benchmark.py`, 4 programs in `benchmarks/`)

Baseline `--no-opt` vs `--release`; identical output required. Snapshot
2026-12-15 (timings machine-specific; regenerate anytime):

| Program | Baseline IR | Optimized IR | Speedup |
|---|---:|---:|---:|
| arithmetic | 36 | 28 | 1.99x |
| calls | 52 | 46 | 2.48x |
| fibonacci | 33 | 34 | 1.16x |
| loops | 29 | 56 | 1.14x |

Totals: 150 → 164 IR lines (includes per-function stack-guard prologues),
median speedup 1.57x, outputs 4/4 match.

## Test & verification

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace            # 349 tests: unit + native end-to-end + GC + selfhost differential
python3 -m unittest discover -s tests/compatibility -p 'test_*.py'   # 8
python3 -m unittest discover -s tests/benchmark -p 'test_*.py'       # 4
python3 scripts/compat.py && python3 scripts/benchmark.py            # regenerate into target/generated/
scripts/test.sh                   # cargo tests + both Python suites
```

349 Rust tests cover every public seam plus native compile-and-run
(incl. `--release`), C runtime unit tests at `-O0`/`-O2`, a deterministic
3,000-case parser fuzz sweep, and the self-hosted lexer differential over
all 100 repository `.ns` files.

## Self-hosting status (Phase 9)

| Component | Status |
|---|---|
| Lexer (`selfhost/lexer.ns`) | Done — token-for-token parity with Rust (kinds, lexemes, spans, errors) |
| Parser | Next |
| AST structures | Not started |
| Symbol table | Not started |
| Semantic analyzer | Not started (crate is a placeholder; work lives in typechecker) |
| Type checker | Not started |
| IR generation | Not started |
| Compiler driver | Not started |

Rust compiler stays functional throughout. Ported code must not rely on
per-file name scoping (not implemented). Embedded NUL bytes in source are
unsupported (NUL-terminated strings).

## Decisions (ADR log, condensed)

| ADR | Decision | Status |
|---|---|---|
| ADR-0001 | Project name navascript | Accepted |
| ADR-0002 | Rust as bootstrap language | Accepted |
| ADR-0003 | LLVM as backend | Accepted |
| ADR-0004 | Textual LLVM IR + external tools | Accepted |
| ADR-0005 | Memory strategy (superseded in part) | Superseded by ADR-0033/0036 |
| ADR-0006 | Numeric model: f64 numbers | Accepted |
| ADR-0007 | Three goals tracked independently | Accepted |
| ADR-0008 | Phase 0 scope (verify LLVM, defer linking) | Accepted |
| ADR-0009 | Shared diagnostics leaf crate | Accepted |
| ADR-0010 | Semantic analysis inside type checker | Accepted |
| ADR-0011 | Type-only console builtin | Accepted |
| ADR-0012 | All tests in top-level tests/ tree | Accepted |
| ADR-0013 | Stack slots instead of SSA phi nodes | Accepted |
| ADR-0014 | IR lowering seam | Accepted |
| ADR-0015 | Phase 5 scope: closures/exceptions deferred | Accepted |
| ADR-0016 | Code splitting; placeholder dirs removed | Accepted |
| ADR-0017 | Phase 6 loop lowering | Accepted |
| ADR-0018 | Phase 6 literals and operators | Accepted |
| ADR-0019 | Arrows as named initialisers | Superseded by ADR-0027 |
| ADR-0020 | Optional chaining lowering | Accepted |
| ADR-0021 | Break/continue in loops | Accepted |
| ADR-0022 | Bigint and optional calls | Accepted |
| ADR-0023 | Generics via monomorphization | Accepted |
| ADR-0024 | Class layout, static dispatch | Accepted |
| ADR-0025 | Unions, nullable references, narrowing | Accepted |
| ADR-0026 | Modules by concatenation | Accepted |
| ADR-0027 | First-class functions and closures | Accepted |
| ADR-0028 | Same-function exceptions | Accepted |
| ADR-0029 | Synchronous async/await and promises | Accepted |
| ADR-0030 | tsc/Node compatibility corpus | Accepted |
| ADR-0031 | IR optimization seam + escape analysis | Accepted |
| ADR-0033 | Growable arena, reserved names, self-host builtins | Accepted |
| ADR-0034 | Tagged values, per-file diagnostics | Accepted (GC part superseded by ADR-0036) |
| ADR-0035 | Self-hosted lexer port | Accepted |
| ADR-0036 | Precise mark-sweep GC, typed layouts | Accepted |
| ADR-0037 | Audit fixes: printing, truthiness, formatting, top-level, parens | Accepted |
| ADR-0038 | Stack-exhaustion guard by SP floor | Accepted |
| ADR-0039 | Complete pre-bootstrap language surface | Accepted |
| ADR-0040 | Rich standard library surface | Accepted |
| ADR-0041 | Utility surface: typeof, conversions, helpers | Accepted |

## Roadmap & remaining work

1. **Phase 9 (in progress):** port parser → AST → symbols → semantic →
   type checker → IR → driver, differential-tested like the lexer.
2. **Phase 10:** three-stage bootstrap (nova0 → nova3 identity), full suite
   and corpus behavior compared at every stage.
3. **Phase 11:** package manager, stdlib docs, LSP/editor, debugger/debug
   info, x86-64 then Linux/Windows targets, security testing, versioning.
4. **Language backlog (any time):** per-file name scoping (blocks natural
   multi-file self-host code), virtual dispatch, cross-function exception
   unwinding, real async + `Promise.all`, arbitrary-precision bigint,
   decorators (needs first-class classes), conditional/mapped types,
   general iterables, `.d.ts`/package resolution.
5. **Standing gates:** both generators must pass after semantic/pipeline
   changes; this document's status tables must be updated with any change
   (the corpus test enforces the case table stays complete).
