# NavaScript

TypeScript-compatible language → native macOS ARM64 executables. v0.1.0.

## Status at a glance

| Area | Status |
|---|---|
| Rust compiler | Complete (Phases 0–8.1 + ADR-0039/0040/0041) |
| Self-hosting | Lexer done; parser next |
| Bootstrap | Not started |
| Production readiness | Not started |
| Compatibility corpus | 30/30 executed pass (26 match, 4 pinned differ), 9 skip |
| Tests | 349 cargo + 12 Python, all passing |

## Build & CLI

| Command | Purpose |
|---|---|
| cargo build --workspace | Build compiler |
| cargo test --workspace | Full test suite |
| target/debug/navascript build examples/fibonacci.ns -o fibonacci | Compile to native executable (prints 55) |
| navasc build FILE -o PATH | Output path (default: source stem) |
| navasc build --release | Aggressive IR + LLVM O3 pipeline |
| navasc build --no-opt | Unoptimized baseline (benchmarks) |
| navasc build --emit-ir | Print final LLVM IR, no linking |
| navasc -V / -h | Version / help |

| Tool | Version |
|---|---|
| macOS | 27.3 arm64 |
| Rust / Cargo | 1.100.1 (Homebrew, no rustup) |
| LLVM | 23.1.7 at /opt/homebrew/opt/llvm (LLVM_SYS_231_PREFIX overrides) |
| Clang | Apple clang 21 |
| Python 3 | 3.14.6 (harness scripts) |
| Node / tsc | 26.15.0 / 7.0.2 (compatibility corpus only) |

## Compiler pipeline

| Crate | Status |
|---|---|
| lexer | Full — byte spans, Unicode identifiers, template mode |
| parser | Full — recovery, depth cap, top-level statements, switch, async arrows |
| ast | Full — dependency-free leaf |
| symbol | Full — scopes, shadowing, per-file SourceMap attribution |
| semantic | Empty placeholder by design (ADR-0010); work in typechecker |
| typechecker | Full* — inference, generics, unions, narrowing, classes, overloads |
| ir | Full — lowering, verifier, printer; stack slots (ADR-0013) |
| optimizer | Full — fold/DCE/inline/escape, re-verified (ADR-0031) |
| codegen | Full — textual LLVM IR, no LLVM bindings (ADR-0004) |
| driver | Full — CLI, module loader, llc/clang orchestration, host triple |

## Language — implemented

| Feature | Notes |
|---|---|
| Literals | number, bigint, string, template (nestable `${}`), boolean, null, undefined |
| Control flow | if/else, while/do/for/for-of, break/continue, switch (fallthrough, exhaustive return), ternary |
| Functions | declarations, arrows, closures, higher-order calls, recursion, overloads (functions) |
| Classes | inheritance, this/super, field initializers, static dispatch |
| Types | number/string/boolean/void/null/undefined/bigint(i64), arrays, objects, unions/intersections, generics (monomorphized), function/Promise types |
| Optional chaining | a?.b / a?.[i] incl. nullable receivers (tagged undefined); optional calls |
| Modules | import/export, relative + extensionless paths, cycle-safe |
| Exceptions | same-function try/catch/finally; unannotated/omitted catch bindings |
| Async | async functions + async arrows; Promise.resolve/then/catch (synchronous) |
| Operators | arithmetic, comparison, logical, **, typeof, compound assignment, ++/-- |
| Comments/strings | line/block comments; single/double quotes, \x/\u escapes |

## Language — partial

| Item | Limit |
|---|---|
| bigint | i64 only; + - * wrap; div/mod/pow checked; prints without n suffix |
| any / mixed unions | Explicit to_any_*/as_* boxing only; no coercion or narrowing |
| exceptions | Same-function only; runtime errors fatal, not catchable |
| async/promises | Synchronous values; no suspension, event loop, rejection, Promise.all |
| arrows | Parameters must be annotated |
| modules | One namespace; no .d.ts, no package resolution |
| generics | No generic aliases, constraints, method overloads |

## Language — not implemented

| Item | Reason |
|---|---|
| Decorators | Needs first-class class values (static class model) |
| Conditional / mapped types | Needs type-level computation engine |
| JSX | No DOM/UI target |
| Virtual method dispatch | Static dispatch only (ADR-0024) |
| Cross-function exceptions | Needs unwinding runtime ABI (ADR-0028) |
| General iterables | for-of is arrays/strings only |
| Per-file name scoping | Single module-wide namespace (ADR-0026) |
| Arbitrary-precision bigint | i64 by documented scope |
| eval | Incompatible with native model (by design) |

## Runtime & standard library

| Area | Status |
|---|---|
| GC | Precise non-moving mark-sweep, typed layouts, root frames, auto + explicit collect (ADR-0036) |
| Stack guard | SP-floor check (RLIMIT_STACK) → diagnosed exit 1 (ADR-0038) |
| OOM / bounds | Fatal diagnostics, exit 1; checked array/string access everywhere |
| Strings | concat/length/index + toUpperCase/toLowerCase (ASCII), trim*, includes, startsWith, endsWith, indexOf, slice, substring, repeat, pad*, split, replace*, charAt, concat |
| Arrays | includes, indexOf, join, slice, concat, at + map/filter/forEach/some/every/find/reduce (IR loops) |
| Objects | keys/values/entries (sorted layout), assign (non-mutating, target-shaped) |
| JSON | stringify (descriptor-typed, compact); parse → tagged boxes (fatal on syntax error) |
| Math | max/min (variadic, NaN-propagating), abs, floor, ceil, round, sqrt, pow, random |
| Conversions | Number/String/Boolean globals; parseInt/parseFloat/isNaN/isFinite |
| Statics | Array.isArray, String.fromCharCode/fromCodePoint, Date.now |
| Console | log (all types, JS number format), error (stderr) |
| Utils | range, assert, sleep, exit, get_env |
| I/O builtins | read_file, write_file, get_argv, str_slice/index_of/char_code_at/compare, char_class, array_push_* |

Documented divergences: push/reverse return new arrays; ASCII-only case mapping; byte indexes; element-only callbacks (reduce initial required); O(n²) map/filter accumulation; null === undefined is true; Array.isArray false for parsed-JSON containers.

## Compatibility (39 cases — regenerate: python3 scripts/compat.py)

| `arithmetic` | match | pass | |
| `array_methods` | match | pass | push/reverse divergence excluded from probe |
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

## Benchmarks (4 programs — regenerate: python3 scripts/benchmark.py)

| Program | Baseline IR | Optimized IR | Speedup |
|---|---:|---:|---:|
| arithmetic | 36 | 28 | 1.99x |
| calls | 52 | 46 | 2.48x |
| fibonacci | 33 | 34 | 1.16x |
| loops | 29 | 56 | 1.14x |

| Metric | Value |
|---|---|
| Total IR lines | 150 → 164 (includes stack-guard prologues) |
| Output match | 4/4 |
| Median speedup | 1.57x |

## Verification

| Command | Expected |
|---|---|
| cargo fmt --all -- --check | clean |
| cargo clippy --workspace --all-targets -- -D warnings | clean |
| cargo test --workspace | 349 pass |
| python3 -m unittest discover -s tests/compatibility -p 'test_*.py' | 8 pass |
| python3 -m unittest discover -s tests/benchmark -p 'test_*.py' | 4 pass |
| python3 scripts/compat.py | 39 cases, fails on any case failure |
| python3 scripts/benchmark.py | 4 benchmarks, fails on output mismatch |
| scripts/test.sh | cargo tests + both Python suites |

## Self-hosting (Phase 9)

| Component | Status |
|---|---|
| Lexer (selfhost/lexer.ns) | Done — parity with Rust over all 100 repo .ns files |
| Parser | Next |
| AST structures | Not started |
| Symbol table | Not started |
| Semantic analyzer | Not started |
| Type checker | Not started |
| IR generation | Not started |
| Compiler driver | Not started |

## Decisions (ADR log)

| ADR | Decision | Status |
|---|---|---|
| ADR-0001 | Project name navascript | Accepted |
| ADR-0002 | Rust as bootstrap language | Accepted |
| ADR-0003 | LLVM as backend | Accepted |
| ADR-0004 | Textual LLVM IR + external tools | Accepted |
| ADR-0005 | Memory strategy | Superseded by ADR-0033/0036 |
| ADR-0006 | Numeric model: f64 numbers | Accepted |
| ADR-0007 | Three goals tracked independently | Accepted |
| ADR-0008 | Phase 0 scope | Accepted |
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

## Roadmap

| Phase | Status | Remaining |
|---|---|---|
| 9 Self-hosting | In progress | Parser → AST → symbols → semantic → typechecker → IR → driver |
| 10 Bootstrap | Not started | nova0 → nova1 → nova2 → nova3 identity, suite per stage |
| 11 Production | Not started | Package manager, stdlib docs, LSP, debugger, x86-64/Linux/Windows, security testing, versioning |
| Language backlog | Deferred items above | Per-file scoping, virtual dispatch, unwinding, real async, arbitrary bigint, decorators, conditional types |
