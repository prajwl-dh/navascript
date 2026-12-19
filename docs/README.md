# NavaScript

TypeScript-compatible language → native macOS ARM64 executables. v0.1.0.
The only other document is PROGRESS.md (tracking, next steps, work log).

## Status at a glance

| Area | Status |
|---|---|
| Rust compiler | Complete (Phases 0–8.1 + spec/stdlib/utils sweeps) |
| Self-hosting | Lexer ported; parser next |
| Bootstrap | Not started |
| Production readiness | Not started |
| Compatibility corpus | 30/30 executed pass (26 match, 4 pinned differ), 9 skip |
| Tests | 349 cargo + 12 Python, all passing |

## Build & CLI

| Command | Purpose |
|---|---|
| cargo build --workspace | Build compiler |
| cargo test --workspace | Full test suite |
| target/debug/navascript build examples/fibonacci.ns -o fibonacci | Compile; prints 55 |
| navasc build FILE -o PATH | Output path (default: source stem) |
| navasc build --release | IR passes + opt O3 + llc O3 + clang O2 |
| navasc build --no-opt | Unoptimized baseline (benchmarks) |
| navasc build --emit-ir | Print final LLVM IR, no linking |
| navasc -V / -h | Version / help |

| Tool | Version used |
|---|---|
| macOS | 27.3 arm64 |
| Rust / Cargo | 1.100.1 (Homebrew, no rustup) |
| LLVM | 23.1.7 at /opt/homebrew/opt/llvm (override: LLVM_SYS_231_PREFIX) |
| Clang | Apple clang 21 |
| Python 3 | 3.14.6 |
| Node / tsc | 26.15.0 / 7.0.2 (corpus only) |

## Compiler pipeline

| Crate | Status |
|---|---|
| lexer | Full — byte spans, Unicode identifiers, template mode |
| parser | Full — recovery, depth cap, top-level statements, switch, async arrows |
| ast | Full — dependency-free leaf types |
| symbol | Full — scopes, shadowing, per-file SourceMap attribution |
| semantic | Empty placeholder by design (ADR-0010); work lives in typechecker |
| typechecker | Full* — inference, generics, unions, narrowing, classes, overloads |
| ir | Full — lowering, verifier, printer; stack slots (ADR-0013) |
| optimizer | Full — fold/DCE/inline/escape behind optimize seam, re-verified |
| codegen | Full — textual LLVM IR; external llc/clang (ADR-0004) |
| driver | Full — CLI, module loader, host-triple detection |

## Language — implemented

| Feature | Notes |
|---|---|
| Literals | number, bigint, string, template (nestable), boolean, null, undefined |
| Control flow | if/else, while/do/for/for-of, break/continue, switch (fallthrough), ternary |
| Functions | declarations, arrows, closures, higher-order calls, recursion, overloads (functions) |
| Classes | inheritance, this/super, field initializers, static dispatch |
| Types | primitives, arrays, objects, unions/intersections, generics (monomorphized), function/Promise types |
| Optional chaining | incl. nullable receivers (tagged undefined); optional calls |
| Modules | relative + extensionless imports, validated exports |
| Exceptions | same-function try/catch/finally; unannotated/omitted catch bindings |
| Async | async functions/arrows; Promise.resolve/then/catch (synchronous) |
| Operators | arithmetic, comparison, logical, **, typeof, compound assignment, ++/-- |

## Language — partial

| Item | Limit |
|---|---|
| bigint | i64 only; + - * wrap; div/mod/pow checked; prints without n suffix |
| any / mixed unions | Explicit to_any_*/as_* boxing only; no coercion or narrowing |
| exceptions | Same-function only; runtime errors fatal, not catchable |
| async/promises | Synchronous values; no suspension, event loop, rejection, Promise.all |
| arrows | Parameters must be annotated |
| modules | One namespace; no .d.ts or package resolution |
| generics | No generic aliases, constraints, or method overloads |

## Language — not implemented

| Item | Reason |
|---|---|
| Decorators | Needs first-class class values |
| Conditional / mapped types | Needs type-level computation engine |
| JSX | No DOM/UI target |
| Virtual dispatch | Static dispatch only (ADR-0024) |
| Cross-function exceptions | Needs unwinding runtime ABI (ADR-0028) |
| General iterables | for-of is arrays/strings only |
| Per-file name scoping | Single module-wide namespace (ADR-0026) |
| Arbitrary-precision bigint | i64 by documented scope |
| eval | Incompatible with native model (by design) |
| Method overloads, async methods | Diagnosed |

## Runtime & standard library

| Area | Status |
|---|---|
| GC | Precise mark-sweep, typed layouts, root frames, auto + explicit collect (ADR-0036); no generations/compacting/finalizers |
| Stack guard | SP floor from RLIMIT_STACK → diagnosed exit 1 (ADR-0038); OOM likewise fatal |
| Strings | concat/length/index + case (ASCII), trim*, search, slice, substring, repeat, pad, split, replace*, charAt, concat (byte indexes) |
| Arrays | includes/indexOf/join/slice/concat/push/reverse/at + map/filter/forEach/some/every/find/reduce loops |
| Objects/JSON | keys/values/entries (sorted layout), assign (non-mutating); stringify (compact), parse → tagged boxes |
| Math | max/min (variadic, NaN-propagating), abs, floor, ceil, round, sqrt, pow, random |
| Conversions | Number/String/Boolean globals; parseInt/parseFloat/isNaN/isFinite; typeof operator |
| Statics | Array.isArray, String.fromCharCode/fromCodePoint, Date.now |
| Console | log (all types, JS number format), error (stderr) |
| Utils | range, assert, sleep, exit, get_env |
| I/O builtins | read_file, write_file, get_argv, str_slice/index_of/char_code_at/compare, char_class, array_push_* |

Documented divergences: push/reverse return new arrays; ASCII case mapping; byte indexes; element-only callbacks (reduce initial required); O(n²) accumulation; sorted object keys; strict null === undefined is true; Array.isArray false for parsed-JSON containers.

## Compatibility (39 cases — regenerate: python3 scripts/compat.py)

| `arithmetic` | match | pass | |
| `array_methods` | match | pass | |
| `arrays_objects` | match | pass | |
| `async_arrows` | match | pass | |
| `async_await` | match | pass | |
| `bigint_log` | differ | pass | Node prints 1n suffix; we print 1 |
| `catch_bindings` | match | pass | |
| `class_field_initializers` | match | pass | |
| `classes` | match | pass | |
| `closures` | match | pass | |
| `conditional_types` | skip | skip | no conditional type syntax |
| `control_flow` | match | pass | |
| `cross_function_exceptions` | skip | skip | same-function handlers only |
| `d_ts_resolution` | skip | skip | relative .ns only |
| `decorators` | skip | skip | outside initial scope |
| `exceptions` | match | pass | |
| `float_format` | match | pass | JS shortest round-trip formatting |
| `functions_inference` | match | pass | |
| `general_iterables` | skip | skip | arrays/strings only |
| `generics` | match | pass | |
| `json` | match | pass | stringify + Object utils |
| `jsx` | skip | skip | no DOM/UI target |
| `lib_dt` | skip | skip | documented subset only |
| `modules` | match | pass | |
| `node_interop` | differ | pass | require diagnosed; no Node runtime |
| `object_log` | differ | pass | Node pretty-prints; we print compact |
| `optional_nullable` | match | pass | |
| `overloads` | match | pass | |
| `per_file_namespaces` | skip | skip | one module-wide namespace |
| `promise_methods` | match | pass | resolve/then/catch |
| `stdlib_math` | match | pass | |
| `string_methods` | match | pass | |
| `strings` | match | pass | |
| `structural_types` | match | pass | |
| `switch` | match | pass | |
| `template_literals` | match | pass | |
| `type_error` | differ | pass | we fail build; tsc emits and runs |
| `typeof_conversions` | match | pass | |
| `virtual_dispatch` | skip | skip | static dispatch only |

## Benchmarks (regenerate: python3 scripts/benchmark.py)

| Program | Baseline IR | Optimized IR | Speedup |
|---|---:|---:|---:|
| arithmetic | 36 | 28 | 2.12x |
| calls | 52 | 46 | 2.22x |
| fibonacci | 33 | 34 | 1.09x |
| loops | 29 | 56 | 1.14x |

| Metric | Value |
|---|---|
| Total IR lines | 150 → 164 (includes stack-guard prologues) |
| Output match | 4/4 |
| Median speedup | 1.63x (2026-12-18 run; timings vary by machine) |

## Verification

| Command | Expected |
|---|---|
| cargo fmt --all -- --check | clean |
| cargo clippy --workspace --all-targets -- -D warnings | clean |
| cargo test --workspace | 349 pass |
| python3 -m unittest discover -s tests/compatibility -p 'test_*.py' | 8 pass |
| python3 -m unittest discover -s tests/benchmark -p 'test_*.py' | 4 pass |
| python3 scripts/compat.py | Regenerates report to target/generated/; non-zero on case failure |
| python3 scripts/benchmark.py | Regenerates; non-zero on output mismatch |

## Self-hosting

| Component | Status |
|---|---|
| Lexer (selfhost/lexer.ns) | Done — token parity with Rust over all 100 repo .ns files |
| Parser | Next |
| AST structures | Not started |
| Symbol table | Not started |
| Semantic analyzer | Not started |
| Type checker | Not started |
| IR generation | Not started |
| Compiler driver | Not started |

## Key decisions

| ADR | Decision |
|---|---|
| ADR-0004 | Textual LLVM IR + external llc/clang tools |
| ADR-0010 | Semantic analysis lives in the type checker (semantic crate empty) |
| ADR-0012 | All tests in top-level tests/ tree, public interfaces only |
| ADR-0013 | Stack slots instead of SSA phi nodes in IR |
| ADR-0016 | Code splitting; placeholder directories removed |
| ADR-0023 | Generics via call-site monomorphization |
| ADR-0024 | Class layout base-first; static dispatch |
| ADR-0026 | Modules by concatenation, validated exports |
| ADR-0027 | First-class functions/closures over shared capture cells |
| ADR-0028 | Same-function exceptions via ordinary branches |
| ADR-0029 | Synchronous promises (no event loop) |
| ADR-0032 | Deterministic IR emission (sorted layouts/globals) |
| ADR-0034 | Tagged values for any/mixed unions; per-file diagnostics |
| ADR-0035 | Self-hosted lexer port |
| ADR-0036 | Precise mark-sweep GC with typed layouts |
| ADR-0037 | Audit fixes: printing, truthiness, number format, top-level stmts |
| ADR-0038 | Stack-exhaustion guard (SP floor) |
| ADR-0039 | Pre-bootstrap language surface completed |
| ADR-0040 | Rich standard library (strings/arrays/Object/JSON) |
| ADR-0041 | Utility surface (typeof, conversions, helpers) |
