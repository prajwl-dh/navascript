# NavaScript — Progress Tracker

The only tracking document. Reference/status lives in README.md (same
folder); this file owns phases, next actions, blockers, and the work log.
Update it with every completed increment — never duplicate README content.

## Milestones

| Milestone | State |
|---|---|
| Foundation (workspace, CLI skeleton, CI) | Done |
| Lexer & parser | Done |
| Type system | Done |
| IR + verifier | Done |
| Native backend (fibonacci prints 55, no Node) | Done |
| Runtime (strings/arrays/objects, fatal errors) | Done |
| Language expansion (loops, arrows, closures, classes, generics, modules, exceptions, async) | Done |
| Compatibility corpus vs tsc/Node | Done (39 cases, 30 executed, 0 failures) |
| Optimization (IR passes + benchmark suite) | Done |
| Representation hardening (tagged any, precise GC, per-file diagnostics) | Done |
| Spec completion sweep (switch, undefined, overloads, templates, etc.) | Done |
| Stdlib + utility surface | Done |
| Self-hosting | In progress — lexer done, parser next |
| Bootstrap (3-stage identity) | Not started |
| Production readiness | Not started |

## Current focus

| Order | Item | Exit evidence |
|---|---|---|
| 1 | Port parser to selfhost/parser.ns | Differential test vs Rust parser (tokens → AST + diagnostics parity) |
| 2 | Port AST, symbol table, semantic pass | Differential tests per component |
| 3 | Port type checker | Differential tests; same diagnostics on corpus programs |
| 4 | Port IR generation + driver | Self-hosted compiler builds a hello-world executable |
| 5 | Three-stage bootstrap identity check | nova2 == nova3 behavior on corpus |

## Blockers & risks

| Item | Impact |
|---|---|
| No per-file name scoping | Ported multi-file compiler code must avoid cross-file name collisions until this lands |
| NUL-terminated strings | Source files with embedded NUL bytes unsupported in self-hosted lexer |
| char_class Unicode tables | Track Rust toolchain Unicode version; regenerate when toolchain moves |
| macOS ARM64 only | x86-64/Linux validation pending until Phase 11 targets begin |

## Verification baseline (2026-12-18)

| Check | Result |
|---|---|
| cargo test --workspace | 349 passed |
| Python harness suites | 12 passed (8 compatibility + 4 benchmark) |
| Compatibility corpus | 39 cases: 26 match, 4 pinned differ, 9 skip, 0 failures |
| Benchmarks | 4/4 output match; 150 → 164 IR lines; median 1.63x |
| Self-hosted lexer differential | Parity over all 100 repository .ns files |

## Work log

| Date | Entry |
|---|---|
| 2026-12-18 | Documentation reset: deleted the legacy 11-file doc set and re-derived these two documents purely from a code audit (crates, runtime header, seeded builtins, corpus JSON, fresh test/compat/benchmark runs). Baseline verified green before writing. |
