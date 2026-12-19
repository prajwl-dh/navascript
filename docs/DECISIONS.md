# NavaScript — Architecture Decision Records (ADRs)

Decisions are numbered and immutable once accepted. A superseding decision gets
a new number and references the old one. Keep entries short and factual.

---

## ADR-0001 — Project name: `navascript`

- **Date:** 2026-11-20
- **Status:** Accepted
- **Context:** The source spec used `nova` in some places and `navascript` in others.
- **Decision:** Use **navascript** as the project/language name. The CLI binary is
  `navascript`. Keep `nova0`/`nova1`/`nova2` as *bootstrap stage* names only, as
  defined by the bootstrap strategy, to avoid confusing the compiler name with
  stage artifacts.
- **Consequences:** All docs, paths, and commands use `navascript`; stage artifacts
  use the `novaN` convention from `ROADMAP.md` Phase 10.

## ADR-0002 — Rust as the bootstrap implementation language

- **Date:** 2026-11-20
- **Status:** Accepted
- **Context:** Need a productive language for initial compiler development;
  self-hosting is a later goal.
- **Decision:** Implement `nova0` in Rust; progressively rewrite in NavaScript
  (Phase 9) while keeping Rust functional.
- **Consequences:** Rust toolchain is a build-time dependency only; final NavaScript
  compilation must not need it.

## ADR-0003 — LLVM as the backend

- **Date:** 2026-11-20
- **Status:** Accepted
- **Context:** Need native ARM64 codegen with optimization; hand-writing
  assembly would be impractical.
- **Decision:** Use LLVM 23.1.6 for instruction selection, register allocation,
  optimization, and object emission; emit LLVM IR from NavaScript IR.
- **Consequences:** LLVM is confined to the `codegen` module. Front end stays
  backend-independent. Do not hardcode target arch; query the triple.

## ADR-0004 — LLVM integration method

- **Date:** 2026-11-20 (decision 2026-11-21)
- **Status:** Accepted
- **Context:** LLVM can be linked in-process via `llvm-sys` or driven as an
  external tool emitting textual IR. The environment has Homebrew LLVM 23.1.6
  with AArch64 and X86 targets, Apple Clang 21, but no `rustup`; `cmake` and
  `ninja` were absent at decision time (both were installed later on
  2026-11-21). Phase 3 already produces a platform-independent IR and a textual
  printer.
- **Options:**
  - A: `llvm-sys` crate with `LLVM_SYS_231_PREFIX=/opt/homebrew/opt/llvm`.
  - B: emit `.ll` and invoke `llc`/`clang` from the driver.
- **Decision:** **Option B.** The compiler emits textual LLVM IR, then invokes
  `llc` (from the detected LLVM prefix) to produce an object and `clang` to
  link it with a tiny C runtime. Reasons: no additional build tooling is
  required, the build stays reproducible on this machine, and the generated
  `.ll` is directly inspectable for debugging. The target triple is queried
  with `llvm-config --host-target`; it is never hardcoded to ARM64.
- **Consequences:** The `codegen` crate depends only on `navascript-ir` and the
  standard library — no LLVM Rust bindings. Build reliability now depends on
  the external toolchain being on `PATH`/at the LLVM prefix; the driver reports
  a clear error if `llc`, `llvm-config` or `clang` is missing.

## ADR-0005 — Memory management strategy

- **Date:** 2026-11-20 (decision 2026-11-21)
- **Status:** Superseded by ADR-0033 (arena growth), ADR-0034 (tagged values) and ADR-0036 (reclamation)
- **Context:** Need a documented strategy for allocation and reclamation; a
  tracing GC is a large undertaking early on.
- **Decision:** Use a **program-lifetime bump arena** in the C runtime. Every
  runtime object (strings, arrays, objects) is allocated from one fixed arena,
  8-byte aligned, and is never individually freed. The arena is released when
  the process exits. Out-of-memory is a fatal runtime error with a clear
  message, not undefined behavior.
- **Consequences:** No reclamation happens during program execution, so long-
  running programs that allocate in loops will grow until the arena is
  exhausted. This is a deliberate, documented divergence from JavaScript's GC
  semantics. The compact ABI keeps the backend simple; a tracing collector or
  reference counting can replace `navascript_alloc` later without changing the IR or
  front end.

## ADR-0006 — Numeric model

- **Date:** 2026-11-20
- **Status:** Accepted (applied in Phases 2–4)
- **Context:** TypeScript `number` is IEEE-754 double; native code may benefit
  from integer representations.
- **Decision:** Use 64-bit floating point for JavaScript-like semantics. The
  type checker models `number` as `Type::Number`, IR as `IrType::Number`, and
  codegen as LLVM `double` with `fadd`/`fsub`/`fmul`/`fdiv`/`frem` and `fcmp`.
  Integer specialization would require benchmark evidence and explicit
  correctness rules.
- **Consequences:** Avoid silent semantic changes when optimizing.

## ADR-0007 — Keep three goals independent

- **Date:** 2026-11-20
- **Status:** Accepted
- **Context:** Compatibility, native compilation, and self-hosting are often
  conflated.
- **Decision:** Track and report them separately; never claim one as evidence
  of another.
- **Consequences:** `COMPATIBILITY.md` and `PROGRESS.md` each
  measure their own goal.

---

## ADR-0008 — Phase 0 scope: verify LLVM, defer linking to Phase 4

- **Date:** 2026-11-20
- **Status:** Accepted
- **Context:** The originating specification lists "Integrate LLVM" in the
  Phase 0 foundation tasks *and* in the Phase 4 native-backend tasks. Linking
  LLVM during Phase 0 would pull backend work forward and break the
  front-end/back-end separation. A review of Phase 0 flagged the mismatch
  between that bullet and the recorded "Phase 0 complete" status.
- **Decision:** Phase 0 verifies the LLVM toolchain (version, targets, tools,
  prefix) and records the integration plan (ADR-0004). Actual LLVM linking,
  code generation and linking of executables belong to Phase 4. Phase 0's
  "complete" status refers to the foundation scope defined in `ROADMAP.md`,
  with this deviation explicitly documented rather than silently assumed.
- **Consequences:** The Phase 0 exit condition is a building CLI and test
  suite, not a native executable. `PROGRESS.md` and `ROADMAP.md` state the
  deviation; no claim of LLVM integration is made before Phase 4.

---

## ADR-0009 — Shared diagnostics leaf crate

- **Date:** 2026-11-20
- **Status:** Accepted
- **Context:** Phase 2 needs the type checker to add diagnostics in the same
  shape as the parser. Keeping `Diagnostic`/`Diagnostics` inside `navascript-parser`
  would force `navascript-typechecker` to depend on the parser for a data type, even
  though it only consumes the AST.
- **Decision:** Move `Diagnostic`, `Severity`, `LineIndex` and `Diagnostics`
  into a new dependency-light crate `navascript-diagnostics` with three real
  consumers (parser, type checker, driver). `navascript-parser` re-exports them, so
  the Phase 1 `parse` seam is unchanged.
- **Consequences:** One sorting/dedup/rendering implementation for every
  front-end phase; no port or sink trait until a second real adapter exists.

---

## ADR-0010 — Semantic analysis lives inside the type checker

- **Date:** 2026-11-20
- **Status:** Accepted
- **Context:** The 12-module architecture lists both "Semantic analyzer" and
  "Type checker" as separate modules. In practice their Phase 2 work — scope
  building, duplicate declarations, name resolution, unknown identifiers — is
  inseparable from symbol-table construction and inference. Splitting them
  would create a shallow middle module that passes data straight through.
- **Decision:** Implement these semantic checks inside `navascript-typechecker`
  behind its single `check` seam. `compiler/semantic/` remains reserved as a
  placeholder; if a genuinely independent semantic pass appears later, it can
  be extracted from the checker without changing the seam.
- **Consequences:** `navascript-semantic` has no implementation in Phase 2. This is a
  documented deviation, not an omission: the checks are implemented and tested
  in `navascript-typechecker`, satisfying "no feature claim without a passing test".

## ADR-0011 — Type-only `console` builtin

- **Date:** 2026-11-20
- **Status:** Accepted
- **Context:** The fibonacci acceptance program calls `console.log`, but the
  runtime stdlib is Phase 5. Without a type for `console`, Phase 2 rejects the
  very program the project uses as its first milestone.
- **Decision:** Seed the checker with a type-only `console` symbol exposing
  `log(value: unknown): void`. No runtime implementation is implied.
- **Consequences:** `examples/fibonacci.ns` type-checks in Phase 2. The real
  `console.log` implementation and its full signature belong to Phase 5.

---

## ADR-0012 — All tests live in the top-level tests/ tree

- **Date:** 2026-11-20
- **Status:** Accepted
- **Context:** Phase 0–2 placed unit tests in `#[cfg(test)]` modules inside each
  crate and binary tests in `compiler/driver/tests/`, while the documented
  repository structure reserved a top-level `tests/` tree that stayed empty.
  That mismatch made the test layout hard to discover and drifted from the
  spec's structure. Cargo only auto-discovers `tests/` at a package root.
- **Decision:** Keep **all** tests under `tests/`, organised by module
  (`ast/`, `diagnostics/`, `lexer/`, `parser/`, `symbol/`, `typechecker/`,
  `driver/`), with each file importing only public interfaces. Register each
  file as an explicit `[[test]]` target in `compiler/driver/Cargo.toml`; add
  dev-dependencies there. No inline test modules remain in `compiler/`.
- **Consequences:** One discoverable test location matching the documented
  repository structure. Tests can reach only public interfaces, so interfaces
  become the test surface by construction. Every new module must add its test
  file under `tests/` and a corresponding `[[test]]` target. `HELP` was made
  public so its content could be tested from outside the driver crate.

---

## ADR-0013 — Stack slots instead of SSA phi nodes in NavaScript IR

- **Date:** 2026-11-21
- **Status:** Accepted
- **Context:** The Phase 3 roadmap allows phi nodes or a documented alternative
  such as stack slots. LLVM's `mem2reg` pass reliably promotes simple stack
  slots to SSA, and our front end already allocates one location per variable.
  Phi insertion during lowering would complicate the lowering, the verifier
  and the planned NavaScript rewrite for no measurable benefit at this stage.
- **Decision:** NavaScript IR uses explicit `alloca`/`store`/`load` stack slots for
  local variables. Control flow is expressed only with unconditional and
  conditional branches; there are no phi nodes. Instruction results are
  SSA-like values but are scoped to their block's dominance region.
- **Consequences:** The verifier checks dominance of value definitions and
  stack-slot allocations. Phase 4 lowers slots to LLVM `alloca` and lets
  optimization promote them. If profiling later shows a need, SSA can be
  introduced as a separate IR pass without changing the front-end seam.

## ADR-0014 — The IR lowering seam

- **Date:** 2026-11-21
- **Status:** Accepted
- **Context:** Phase 3 needs a platform-independent representation that Phase 4
  can lower to LLVM. The driver already owns the parsed program, the typed
  program and the source text.
- **Decision:** `navascript_ir::lower(&Program, &TypedProgram, &str) -> LowerOutput`
  is the single external seam. `LowerOutput` owns an `IrModule` plus
  `Diagnostics` in the same shape as earlier phases. `verify` and `print` are
  separate public functions because the verifier and IR debug output are
  explicit roadmap deliverables with real callers (driver, tests).
- **Consequences:** IR depends only on `navascript-ast`, `navascript-diagnostics` and
  `navascript-symbol` — never LLVM. The driver calls parse → check → lower and
  renders diagnostics from all three uniformly.

---

## ADR-0015 — Phase 5 scope: closures and exceptions deferred

- **Date:** 2026-11-21
- **Status:** Accepted (closures delivered by ADR-0027; exceptions by ADR-0028)
- **Context:** The Phase 5 roadmap lists closures/function values and
  exceptions alongside strings, arrays and objects. Closures require first-
  class function values, captured environments and an indirect-call ABI;
  JavaScript-style exceptions require unwinding support across generated
  frames. Neither exists in the IR or the LLVM backend yet.
- **Decision:** Implement strings, arrays, objects, arena allocation and fatal
  runtime error reporting in Phase 5. Defer closures and exceptions to Phase 6,
  recording them in `COMPATIBILITY.md`. Runtime bounds/field errors terminate
  the process with a diagnostic; this is a documented divergence from JS
  exceptions.
- **Consequences:** At the time no claim of exception support was made and
  `throw`/`try` were unparsed, so there was no silent miscompilation. ADR-0028
  later delivered same-function exceptions behind the existing `lower`/
  `generate` seams; cross-frame unwinding remains out of scope.

---

## ADR-0016 — Code splitting and removal of placeholder directories

- **Date:** 2026-11-21
- **Status:** Accepted
- **Context:** Several implementation files had grown past 600 lines
  (`parser/src/lib.rs`, `ir/src/lower.rs`, `codegen/src/lib.rs`,
  `typechecker/src/checker.rs`, `runtime/navascript_runtime.c`) and the repository
  carried empty `.gitkeep` directories for features not yet implemented.
  This made navigation harder and blurred the seams described in
  `DESIGN.md`.
- **Decision:** Split each large module into private implementation files
  behind its existing public seam (`parse`, `check`, `lower`, `generate`,
  `tokenize`). Split the C runtime into `runtime/{memory,strings,arrays,objects,
  console}/` sources plus a shared header, with `runtime/navascript_runtime.c`
  reduced to the process entry point. Remove empty placeholder directories
  (`bootstrap/`, `stdlib/`, `benchmarks/`, `runtime/exceptions/`,
  `tests/compatibility/`); recreate them when the corresponding phase begins.
- **Consequences:** All compiler public seams (`parse`, `check`, `lower`,
  `generate`) and every test target are unchanged; all 120 tests still pass.
  Two incidental public items of the runtime bundle changed:
  `navascript_codegen::RUNTIME_C` became `RUNTIME_FILES` (the runtime is now multiple
  sources), and `navascript_driver::build::emit_native` takes that source list. Both
  are build plumbing, not compiler interfaces, and their callers were updated
  in the same change. Files are now typically 100–300 lines. Each crate keeps
  one public façade and private internal modules, matching the deep-module
  philosophy. Most files are now 100–300 lines; two orchestration files
  (`ir/verify.rs`, `codegen/instructions.rs`) remain larger because splitting
  them further would obscure a single algorithm rather than clarify it.
  Future phases add directories only when they contain code.

---

## ADR-0017 — Phase 6 loop lowering

- **Date:** 2026-11-21
- **Status:** Accepted
- **Context:** Phase 6 adds `while`, `do-while`, C-style `for` and `for-of`.
  TypeScript allows loops at program scope, and `for-of` has both a declaration
  (`let x of xs`) and an assignment (`x of xs`) form. The `of` token is widely
  used as an ordinary identifier, so making it a reserved keyword would break
  existing programs.
- **Decision:** Loops lower to basic-block back edges with no new instruction
  kinds; `for-of` over arrays/strings is desugared to an index stack slot plus
  `ArrayLength`/`StringLength` and `ArrayGet`/`StringCharAt`, so ADR-0013's slot
  model still applies. Program-scope loops become `ItemKind::Stmt` items lowered
  into the synthetic `main`; other statement kinds are not allowed at top level.
  `of` is recognised contextually in `for` headers only. Loop lowering lives in
  a private `ir/loops.rs` behind the existing `lower` seam.
- **Consequences:** No IR verifier or codegen changes were needed. `for-of` is
  limited to arrays and strings, as are arbitrary iterables. `while (true)` /
  `for (;;)` bodies that always return are treated as non-fallthrough rather
  than producing a spurious diagnostic. `break`/`continue` were later added in
  ADR-0021; this ADR's size guidance is still met.

---

## ADR-0018 — Phase 6 literals and operators

- **Date:** 2026-11-21
- **Status:** Accepted
- **Context:** Phase 6's second syntax increment adds compound assignment,
  `++`/`--`, `**`, ternary, based integer literals with separators, Unicode
  identifiers and `\x`/`\u` escapes. Ternary can introduce basic blocks from
  inside any expression, while the existing `return` lowering assumed one
  block per statement.
- **Decision:** Ternary lowers to a result stack slot written in both arms and
  read in a join block (consistent with ADR-0013). `**` maps to the LLVM
  `@llvm.pow.f64` intrinsic, declared in codegen only. Radix-prefix knowledge
  lives in one shared `navascript_lexer::radix_prefix` helper used by both the
  scanner and parser. Invalid `\x`/`\u` escapes are lex diagnostics, never
  silently decoded to an empty string. The three files that grew past ADR-0016's
  size guidance were split into private modules behind their existing façades.
- **Consequences:** `return` and other statement lowering now use the current
  block after expression lowering, not the incoming block. At this point bigint,
  arrow functions and optional chaining were still unsupported (they were
  delivered in later Phase 6 increments; see ADR-0019, ADR-0020 and ADR-0022).
  No new runtime ABI functions were needed.

---

## ADR-0019 — Arrow functions as named initialisers

- **Date:** 2026-11-21
- **Status:** Superseded by ADR-0027 (the named-initialiser restriction and the
  "captured locals are diagnosed" rule no longer apply)
- **Context:** Phase 6 adds arrow expressions, but IR supports only direct
  named calls, and ADR-0015 defers captured environments and function values.
  Inferring an unannotated arrow parameter as `Unknown` let a wrong argument
  type compile successfully and produce a bogus value.
- **Decision:** Arrow initialisers lower to a named IR function named after the
  binding; calls resolve through that name. Parameters must have type
  annotations, checked before lowering. Captured locals and arrows used as
  values are diagnosed, never silently miscompiled. The checked function type's
  return type is scoped to arrow lowering rather than changing the general
  type-to-IR mapping. `parser/arrows.rs` and `typechecker/arrows.rs` keep the
  touched files within ADR-0016's size guidance.
- **Consequences:** At the time, first-class function values, higher-order
  functions and closures remained unsupported and were recorded in
  `COMPATIBILITY.md`. No new LLVM declarations or runtime ABI were needed.
  ADR-0027 supersedes the named-initialiser restriction: arrows now lower to
  closure values in any expression position.

---

## ADR-0020 — Optional chaining lowering

- **Date:** 2026-11-21
- **Status:** Accepted
- **Context:** Phase 6 adds `a?.b` and `a?.[i]`. The existing `==` instruction
  has no pointer-comparison semantics, and reusing it for null checks would
  change comparison behaviour for every string expression.
- **Decision:** Introduce a dedicated `IsNull` IR instruction that codegen emits
  as `icmp eq ptr <value>, null`. Optional accesses allocate a result stack
  slot, branch to a null block (storing `null`) or a value block (performing the
  normal member/index access), then join. The checker allows only
  reference-typed results; scalar results and assignment through `?.` are
  diagnosed. The access descriptor is an enum-backed struct so member and
  index forms cannot be confused.
- **Consequences:** Existing `==`/`!=` semantics are untouched. Since no
  nullable object/array value can currently be constructed, the null branch is
  unobservable at the time, and results were typed `T` until unions landed in
  ADR-0025 (which made null tests and narrowing observable; a nullable `?.`
  receiver is still diagnosed).
  Optional calls `a?.()` were added in ADR-0022: the
  AST records the `optional` flag; named callees lower as direct calls and
  function values as indirect calls (ADR-0027). No null branch is emitted
  because callable values cannot be null. This is a documented limitation, not
  a silent miscompile; callability and arity are still checked, so `null?.()` is
  diagnosed. A nullable `?.` receiver is likewise diagnosed (see ADR-0025).

---

## ADR-0021 — Break and continue in loops

- **Date:** 2026-11-21
- **Status:** Accepted
- **Context:** Loops had no early-exit statements. `break` and `continue` need
  different targets (`continue` must reach the `for` update expression, the
  `do-while` condition block or the `while` header), and an always-abrupt loop
  body must not cause a targeted block to be removed.
- **Decision:** `FunctionBuilder` keeps a stack of `LoopContext` values with
  `break_target`, `continue_target` and a `has_jump` flag. `with_loop` pushes the
  context, lowers the body and pops it; `break`/`continue` branch to the chosen
  target and mark `has_jump`. Loop lowering consults `has_jump` before deleting
  otherwise-unreachable condition/update blocks. The type checker tracks
  `loop_depth` and diagnoses jumps outside loops; the IR repeats the check as a
  defence in depth.
- **Consequences:** Nested loops resolve to the innermost context. Loop jumps
  are ordinary `br` terminators, so no new LLVM instruction was needed. The
  extra `for_of.rs` module keeps `loops.rs` within ADR-0016's size guidance.

---

## ADR-0022 — Bigint and optional calls

- **Date:** 2026-11-21
- **Status:** Accepted
- **Context:** The last syntactic rows of `COMPATIBILITY.md` §6 were bigint
  literals (`123n`) and optional calls (`a?.()`). The bigint row's own reason
  named three gaps: the suffix was not parsed, and there was no `bigint` type in
  the checker or runtime. A literal with no operations, however, is not testable
  as a feature, so the minimum useful implementation includes integer operators.
  Optional calls needed to coexist with the existing direct-call-only IR.
- **Decision:** The lexer recognises a word-final `n` suffix after an integer
  (radix prefixes and `_` separators included) as `TokenKind::BigInt`; a suffix
  on a fractional/exponent form is a lex diagnostic, and a suffix followed by an
  identifier character is not a bigint. `decode_bigint` parses through `i128`
  and diagnoses values outside `i64`. `bigint` is a checker primitive
  (`Type::BigInt`) lowering to LLVM `i64` (`IrType::BigInt`, `Value::BigInt`);
  bigint operators use a dedicated `Instruction::BigIntBinary` and
  `UnaryOp::NegBigInt`. `+ - *` use LLVM i64 semantics (wrap), while div, mod and
  power call checked runtime helpers (`runtime/bigint/bigint.c`) that diagnose
  zero divisors, negative exponents and overflowing powers. Bigint arrays and
  objects use new i64 slot accessors. Optional calls are parsed as `Call` with
  an `optional` flag and share call type checking; at the time they lowered as
  direct calls (see ADR-0020), and ADR-0027 added indirect calls for function
  values. Shared call-tail parsing lives in `parser/calls.rs`; shared
  instruction result-type logic lives in `ir/results.rs` and is used by both the
  verifier and codegen.
- **Consequences:** Bigint is *not* arbitrary precision; mixing it with `number`
  is diagnosed rather than coerced, and `+ - *` wrap on overflow. Optional calls
  have no null branch because callable values cannot be null (ADR-0027). The unified
  result-type mapping also corrected a pre-existing `And`/`Or` divergence
  between verifier and codegen. Arbitrary precision and nullable callables
  remain out of scope; first-class functions were delivered later in Phase 6 by
  ADR-0027 (optional calls on a function value are still non-nullable).

---

## ADR-0023 — Generics via call-site monomorphization

- **Date:** 2026-11-21
- **Status:** Accepted
- **Context:** Phase 6 adds generics to broaden TypeScript compatibility. NavaScript
  IR has concrete types only — every function has a fixed signature and a named
  LLVM symbol — so there is no representation for an unbound type parameter at
  the backend. A "generic" function lowered with `Opaque` parameters would
  silently miscompile. Generic *type references* also need the checker's
  declaration registry to know a generic's parameter names, which the free
  `resolve_type` helper does not have.
- **Decision:** `Type::TypeParam(String)` represents a parameter inside a
  generic declaration. `Checker::resolve` is the single type resolver: it
  applies declaration substitutions, resolves `Box<T>` references from the
  registered generic interfaces, and emits diagnostics for unknown generics or
  wrong type-argument arity. At a call, declared parameter types are unified with
  actual argument types (or explicit type arguments) to produce a `Subst`, which
  is recorded on the call's span for IR. The IR skips generic templates and emits
  a specialization per distinct type-argument combination on demand, with a
  structural name mangling (`id__number`, `first__number_array`,
  `id__object_1_a_number`) and numeric disambiguation against user-defined
  names. Recursive calls reuse a reserved specialization. Function signatures
  in IR come from the checker's resolved types, not AST annotations. The helpers
  live in private `typechecker/generics.rs`, `ir/generics.rs` and
  `parser/calls.rs` behind the existing seams. Generic type aliases are
  deliberately out of scope.
- **Consequences:** Each instantiation produces a separate native function;
  there is no cross-instantiation sharing or generic code reuse. Constraints,
  higher-kinded types and inference across call boundaries beyond argument
  unification are unsupported. Because monomorphization is driven by recorded
  type arguments, an unbound `TypeParam` is diagnosed instead of reaching
  codegen as `Opaque`.

---

## ADR-0024 — Class layout and static dispatch

- **Date:** 2026-11-21
- **Status:** Accepted
- **Context:** Phase 6 adds classes and inheritance. NavaScript objects are flat
  arrays of 8-byte slots, and IR functions have concrete signatures. A derived
  instance has more fields than its base, so a base method that indexes `this`
  by position could read a different field than the same index in the derived
  object. Structural class identity also made method dispatch depend on hash-map
  iteration order when two classes shared a field layout.
- **Decision:** Class instances use a nominal `Type::ClassInstance { name,
  fields }`, where `fields` is ordered base-first, inherited fields preceding
  derived ones. `IrType::Object` preserves that order, so every method in a
  hierarchy agrees on slot indices. Method resolution walks the base chain and
  targets the function named `<DeclaringClass>_<method>`; a receiver without
  class identity is diagnosed rather than guessed. Constructors are inherited
  when a derived class declares none, `super(args)` emits a direct call to the
  base constructor on `this`, and methods/constructors lower to named functions
  with `this` as parameter 0. Class checking and shape resolution are split into
  private `typechecker/class_check.rs` and `typechecker/classes.rs`; lowering
  lives in `ir/classes.rs`.
- **Consequences:** Dispatch is static — there are no virtual methods, so a
  base-typed reference calls the base implementation. Field initialisers are
  unsupported; fields are assigned in constructors. Full nominal subtyping and
  virtual dispatch remain out of scope and are recorded in `COMPATIBILITY.md`.

---

## ADR-0025 — Unions, nullable references and narrowing

- **Date:** 2026-11-21
- **Status:** Accepted
- **Context:** ADR-0020 deferred a unions ADR and left optional-chaining results
  typed `T` because no nullable value could be represented. Phase 6 now adds
  `A | B` / `A & B`, but NavaScript values are unboxed and untagged: `number | string`
  has no single native representation, and storing `null` in a numeric slot
  would produce invalid LLVM IR.
- **Decision:** Union and intersection types are normalized and resolved in the
  checker. Assignability for unions is order-independent (every actual member
  must match some target member). The checker rejects unions whose members do
  not share a runtime representation, and rejects nullable primitives; only
  nullable reference types (`T | null`) are lowered. For those, the IR uses the
  reference member's pointer representation and the existing `IsNull`
  instruction, so null tests and narrowing are observable. The checker does not
  yet accept a nullable receiver for `a?.b`, so that branch is emitted but not
  reachable through `?.` (recorded in `COMPATIBILITY.md`). Optional object
  properties resolve to `T | null` and may be omitted; omitted fields are
  initialized to null (references) or zero (scalars). Intersections merge their
  object fields in sorted order so member indices match object literals.
  Narrowing refines symbol types for null tests in `if`, `while`, `&&` and
  `||`; it lives in a private `typechecker/narrowing.rs`.
- **Consequences:** Partially superseded by ADR-0034: mixed-representation
  unions now lower to tagged values with checked conversions. Discriminated
  narrowing, ternary/post-assignment flow analysis and optional parameters
  remain out of scope and are recorded in `COMPATIBILITY.md`.

---

## ADR-0026 — Modules by concatenation

- **Date:** 2026-11-24
- **Status:** Accepted
- **Context:** Phase 6 adds modules. The compiler's seams (`parse`, `check`,
  `lower`, `generate`) all accept one program and one source string; threading
  `FileId` and per-file diagnostics through every phase would be a much larger
  change than this increment warrants.
- **Decision:** The driver resolves the import graph from the entry file before
  compilation. Each file is parsed once to discover its imports, visited paths
  are deduplicated (so cycles and diamonds terminate), extensionless specifiers
  gain `.ns`, and file texts are concatenated in dependency order. The existing
  seams then see one program. `import { ... } from "..."` and `export
  <declaration>` are AST items; exported declarations are collected from
  `export` wrappers and imports are validated against them. `from` stays
  contextual so it remains a valid identifier outside import statements. The
  loader lives in `compiler/driver/src/modules.rs` behind the build pipeline.
- **Consequences:** All files share one namespace — non-exported names are
  visible across files, and two modules declaring the same name collide.
  Originally diagnostics pointed into the concatenated source; ADR-0034 added
  a `SourceMap` so they name the originating file and its own line/column.
  Resolution covers relative `.ns`/extensionless paths only; `.d.ts`, packages
  and per-file name scoping are out of scope and recorded in `COMPATIBILITY.md`.

---

## ADR-0027 — First-class functions and closures

- **Date:** 2026-11-24
- **Status:** Accepted (supersedes ADR-0019's named-initialiser restriction; the
  `console.log` and parenthesised-type consequences below were superseded by
  ADR-0037)
- **Context:** The next Phase 6 priority item after modules is closures and
  higher-order functions (ADR-0015). ADR-0019 lowered arrow initialisers to
  named functions with direct calls, which cannot express a function stored in
  a variable, passed as an argument, returned from a call or placed in a
  collection, nor an arrow that captures a surrounding local. IR had no
  function type and no indirect call.
- **Decision:** A function value is a GC-allocated NavaScript object: slot 0
  holds the code pointer and the remaining slots hold captured bindings in
  sorted name order. `IrType::Function` maps to LLVM `ptr`; `Instruction::ClosureNew`
  allocates the object and `Instruction::CallIndirect` casts slot 0 to the
  statically known function signature and passes the object as a hidden first
  parameter. Captured bindings are shared one-slot cells, so writes from a
  closure and its enclosing frame are mutually visible; nested closures share
  the same cell. `this` is captured by value (it is never reassigned). Named
  functions used as values get zero-capture thunks that adapt the ordinary
  signature to the closure convention. Arrows lower in any expression position;
  the checked function type supplies parameter and return types. All lowering
  stays behind the unchanged `lower` seam, split across `ir/closures.rs`,
  `ir/closure_names.rs` and `ir/bindings.rs` (ADR-0016), and codegen reuses the
  existing object slot accessors with no new runtime ABI.
- **Consequences:** Higher-order functions, returned closures, function values
  in arrays/object fields, nested closures and shared mutable captures run
  natively (`examples/closures.ns`, ADR tests in `tests/`). Calls through a
  non-function value, wrong argument types and unannotated arrow parameters are
  diagnosed. Function values are not nullable, so optional calls still emit no
  null branch; recursion via a captured `const` arrow binding is unsupported
  because the binding is not initialised when the arrow is created — use a
  named function. `console.log` of a function value is diagnosed by the backend
  rather than printing raw bytes. Parenthesised nested function types in return
  annotations need a type alias due to a parser ambiguity.

---

## ADR-0028 — Same-function exceptions

- **Date:** 2026-11-24
- **Status:** Accepted (supersedes ADR-0015's "no exception support" consequence)
- **Context:** The next Phase 6 priority item after closures is exceptions
  (ADR-0015). Full JavaScript exceptions require unwinding across generated
  frames, which the IR and backend do not support; adding `setjmp`/`longjmp` or
  landing pads would be a much larger change than this increment warrants.
- **Decision:** `throw`/`try`/`catch`/`finally` lower as ordinary IR control
  flow inside one function. A `throw` stores its value in the enclosing try's
  typed slot and branches to the catch block; the try body and catch converge
  through `finally` into a join block. A catch whose block has no throwing
  predecessor is omitted so unreachable blocks cannot fail verification. The
  resolved catch type is recorded on the catch binding's span so aliases lower
  to concrete IR types. Exception context is suspended when entering a named
  function or arrow, so a handler from an enclosing function cannot catch a
  throw there. Checking lives in private `typechecker/exceptions.rs` and
  lowering in private `ir/exceptions.rs`, both behind the existing `check` and
  `lower` seams (ADR-0016). No new runtime ABI or LLVM instructions were added.
- **Consequences:** Nested try/catch/finally with same-function throws runs
  natively (`examples/exceptions.ns`). Unsupported cases are diagnosed rather
  than silently miscompiled: throwing without a handler in the same function,
  `throw` in catch/finally (which would bypass `finally`), `return`/`break`/
  `continue` out of protected regions, unannotated catch bindings, and thrown
  values that do not match the catch type. `try` requires a catch clause;
  `finally`-only try and untyped/anonymous `catch (e)` are not supported.
  Runtime bounds/field errors remain fatal (not catchable), and cross-function
  unwinding is deferred until the IR has a real unwind model.

---

## ADR-0029 — Synchronous async/await and promises

- **Date:** 2026-11-24
- **Status:** Accepted (completes the Phase 6 expansion list)
- **Context:** The final Phase 6 item is "Async/await and promises". Full
  JavaScript promises require suspension, an event loop and a microtask queue;
  none exist in the single-threaded native runtime. Adding them would be a
  larger change than this increment, and a misleading partial implementation
  would silently miscompile TypeScript (README working rule).
- **Decision:** `async function` wraps every returned value in a promise object
  with one `__value` slot; `await promise` reads that slot synchronously. The
  layout and wrap/unwrap helpers live in private `ir/promises.rs` behind the
  `lower` seam (ADR-0016). The checker adds a built-in `Promise<T>` generic and
  a `Type::Promise` variant; the resolved type is recorded on function
  signatures, and `Promise<void>` maps to `void` so an async function without a
  return lowers cleanly. `await` is allowed at program scope (module
  concatenation makes it the module body) and in async functions; elsewhere it
  is diagnosed. Only `async function` declarations are parsed.
- **Consequences:** `examples/async_await.ns` runs natively, including promises
  stored in collections. There is **no** suspension, event loop, microtask
  queue, `.then`/`.catch`, `Promise.resolve` or `Promise.all`; `async` arrows
  and methods and out-of-context `await` are diagnosed, not silently accepted.
  These gaps are recorded in `COMPATIBILITY.md` §6. Cross-frame unwinding and a
  real scheduler remain deferred; ADR-0007 keeps this separate from the
  TypeScript-compatibility and native-compilation goals.

---

## ADR-0030 — Measuring compatibility with a tsc/Node corpus

- **Date:** 2026-11-25
- **Status:** Accepted
- **Context:** Phase 7 needs a measured, reproducible compatibility report, not
  another hand-written claim in the matrix. `tsc` reports type errors through
  its exit status but still emits JavaScript by default, and NavaScript's
  deliberate divergences range from different output to a diagnosed build
  failure; a naive "both commands exited successfully" comparison would score
  both cases incorrectly.
- **Decision:** Keep one case per feature in
  `tests/compatibility/corpus/<id>/` (`case.json`, `program.ts`, `program.ns`).
  Split the harness into a CLI façade (`scripts/compat.py`), a testable logic
  seam (`scripts/compat_core.py`) and a pure renderer (`scripts/compat_report.py`).
  Compare normalised stdout and exit status of tsc-emitted JavaScript under
  Node against the native NavaScript binary. Classify each case as `match`,
  `differ` or `skip`; require differ cases to pin the measured Node output and
  the expected NavaScript outcome (exact output or build failure). Render a
  deterministic Markdown report (`docs/COMPATIBILITY_REPORT.md`) with no
  timestamps, versions or machine paths, and verify it in CI with `--check`.
- **Consequences:** A crash or arbitrary output cannot be counted as the
  documented divergence, and a rerun on another machine is byte-identical.
  Skipped cases are declared from `COMPATIBILITY.md` §6 rather than executed,
  so skip counts are manifest counts, not observations. The reference is the
  runtime behaviour of emitted JavaScript, so tsc type errors do not fail a
  case; `type_error` documents this explicitly. The corpus complements, rather
  than replaces, the compatibility matrix and its unsupported-feature register.

---

## ADR-0031 — IR optimization seam and practical escape analysis

- **Date:** 2026-11-25
- **Status:** Accepted
- **Context:** Phase 8 requires measurable improvements without correctness
  loss. The IR has typed stack slots, single-block helper functions and pure
  instructions; the backend already emits textual LLVM IR (ADR-0004) and LLVM
  ships an external `opt` tool. Earlier attempts to rename only operands during
  inlining left the call result undefined, which the verifier rejected and the
  driver silently discarded — statistics must therefore reflect passes that
  actually survive verification.
- **Decision:** Expose one seam, `navascript_optimizer::optimize(&IrModule,
  Level) -> OptimizeOutput`, with private passes for constant/branch folding,
  dead instruction and unreachable-block elimination, small side-effect-free
  inlining, and escape analysis that promotes single-block, single-store slots
  to SSA values. Every rewritten instruction result is renamed along with its
  operands. The returned module is re-verified; a failure falls back to the
  input with zeroed statistics. Driver levels are `None` (`--no-opt`), `Minimal`
  (debug: folding/DCE) and `Aggressive` (release: plus inlining and escape
  analysis). Release additionally runs `opt -passes=default<O3>` before `llc`,
  through the shared `build::optimize_llvm_ir` seam used by both the native
  pipeline and `--emit-ir`. Operand/result/slot accessors live in private
  `ir/access.rs`; IR data types and public seams are unchanged.
- **Consequences:** Benchmarks improved from 108 to 104 LLVM IR instructions
  with 4/4 wall-clock speedups above 1x and unchanged output; the Phase 7
  compatibility report stayed byte-identical. Escape analysis is deliberately
  local: slots shared across blocks or captured by closures remain future work.
  Tagged values and GC were delivered in Phase 8.1 (ADR-0034; the collector
  was replaced by precise mark-sweep in ADR-0036). LLVM may unroll a loop and raise its instruction count while reducing
  runtime (`loops`), so wall-clock time is the decisive benchmark metric.

---

## ADR-0033 — Growable arena, reserved generated names and self-hosting builtins

- **Date:** 2026-11-25
- **Status:** Accepted; allocation/reclamation superseded by ADR-0036 (reserved names and self-hosting builtins remain)
- **Context:** The pre-bootstrap audit found that a fixed 16 MiB arena, no
  process arguments and no file I/O make it impossible to write the compiler
  driver in NavaScript. It also found that user `main` and generated
  `arrow_N`/`fnvalue_*` names could collide with compiler-generated functions,
  and that hash-order emission made LLVM IR non-reproducible.
- **Decision:** Keep program-lifetime allocation but grow the arena in linked
  chunks (1 MiB doubling to 64 MiB) without moving existing pointers. Reserve
  the `__navascript_` prefix and all names containing `__` for generated code;
  the synthetic entry is `__navascript_entry` and user `main` gets a separate
  LLVM symbol. Emit object-name globals in sorted order. Add typed stdlib
  builtins backed by `runtime/io/io.c` — `read_file`, `write_file`, `get_argv`,
  `str_slice`, `str_index_of`, `str_char_code_at`, `str_compare`,
  `array_push_number`, `array_push_string` — and pass OS arguments through the
  runtime entry bridge. Numeric arguments use LLVM `double` so checker types
  and C signatures agree without implicit conversion at the call boundary.
- **Consequences:** A compiler written in NavaScript can read source files,
  inspect argv, process text and write artifacts. This ADR grew the arena but
  did not reclaim memory; ADR-0034 added collection and ADR-0036 replaced it
  with precise mark-sweep with automatic and explicit collection. All generated
  names are now impossible to declare in user
  source, and IR emission is byte-reproducible. The fixes and remaining
  long-term gaps are recorded in `PROGRESS.md` and `COMPATIBILITY.md` §6.

---

## ADR-0034 — Tagged values, conservative GC and per-file diagnostics

- **Date:** 2026-11-25
- **Status:** Accepted (collector portion superseded by ADR-0036)
- **Context:** Phase 8.1 closes the representation gaps found before the
  compiler rewrite: `any` and mixed unions need a common runtime layout,
  reclamation needs block boundaries and root discovery, and diagnostics need
  to name the file that produced them.
- **Decision:** Add `Type::Any` / `IrType::Dynamic` backed by a runtime
  `NavaScriptValue` with a tag and payload union. Boxing and unboxing are
  explicit builtins with checked tags; assignability requires both sides to be
  tagged. Unions with mixed runtime categories use the tagged representation,
  while nullable reference unions keep the pointer representation. Add a
  mark-sweep collector: every allocation carries a header, roots come from the
  live stack range and AArch64 callee-saved registers, and recycled blocks are
  re-linked into the live list for future marking (the conservative collector
  was later replaced by precise typed mark-sweep in ADR-0036). `collect()` and
  `live_bytes()` are typed builtins. Add `SourceMap` so
  diagnostics map concatenated offsets back to originating files. All category
  decisions use `Type::runtime_category` in the dependency-free symbol leaf.
- **Consequences:** A compiler written in NavaScript can use dynamic values and
  reclamation. The original conservative collector was architecture-specific
  and could retain false positives; ADR-0036 supersedes that design with
  precise root frames and typed tracing. Per-file **name scoping** is not
  delivered by this ADR — imports still share one namespace.

---

## ADR-0035 — Self-hosted lexer port and Unicode classification builtin

- **Date:** 2026-12-15
- **Status:** Accepted
- **Context:** Phase 9 starts by porting the compiler to NavaScript. The Rust
  lexer accepts Unicode alphabetic identifier starts and continues, Unicode
  numeric digits, and Unicode whitespace, but NavaScript has no character
  classification builtin. Differential parity also requires the same token
  kinds, lexemes, half-open UTF-8 byte spans and error messages as
  `navascript_lexer::tokenize`.
- **Decision:** Add `char_class(code: number): number` backed by generated
  Unicode range tables in `runtime/unicode/unicode.c` (1 whitespace,
  2 alphabetic, 4 numeric, summed flags), wired through the type checker,
  LLVM declarations and runtime tests. Port the lexer to `selfhost/lexer.ns`
  exposing `tokenize(source: string): Lexed`, with token kind numbers matching
  Rust `TokenKind` discriminant order and a deterministic dump driver in
  `selfhost/lexer_main.ns`. Add `tests/selfhost/lexer.rs` to build the driver
  natively and compare it against the Rust lexer on targeted cases and all
  repository `.ns` sources. Seed the documented `str_compare` builtin so the
  self-hosting stdlib surface matches ADR-0033.
- **Consequences:** The lexer is verified against the Rust implementation and
  the Rust compiler remains the compiler of record. Unicode tables track the
  current Rust toolchain's Unicode version; source containing embedded NUL
  bytes is unsupported because NavaScript strings are NUL-terminated.
  `selfhost/lexer.ns` relies only on existing language features and does not
  depend on per-file name scoping.

---

## ADR-0036 — Precise mark-sweep GC and typed runtime layouts

- **Date:** 2026-12-15
- **Status:** Accepted (supersedes the collector portion of ADR-0034)
- **Context:** The conservative collector scanned a stack address range and
  hardcoded AArch64 callee-saved registers (`x19`–`x29`). That is
  architecture-dependent, can retain garbage on false pointer matches, and
  cannot safely distinguish pointer fields from raw payload bytes in tagged
  aggregate layouts. It also required explicit `collect()` calls and split
  headers from slots across allocations.
- **Decision:** Replace it with a precise non-moving mark-sweep collector.
  Every block carries a typed GC kind (`RAW`, `ARRAY`, `OBJECT`, `BOX`) and
  layout metadata; arrays record whether slots hold pointers, objects carry a
  static per-field pointer mask, closures exclude their raw code-pointer slot,
  and boxes trace reference payloads. Compiled functions register root frames
  of pointers to live pointer cells (parameters, pointer stack slots and
  pointer SSA results) via `navascript_gc_push_frame`/`pop_frame`; runtime
  globals use `navascript_gc_add_global_root`. A pointer-membership hash map
  validates candidates so non-heap pointers in traced cells are ignored.
  Collection runs on explicit `collect()` and automatically at allocation
  safe points when bytes allocated since the last collection reach
  `max(8 MiB, 2 * live_bytes)`. Blocks are 16-byte aligned and recycled via a
  free list inside growable chunks; adjacent free blocks are coalesced during
  sweep. Array/object headers and slots live inline in one block. Signed index
  validation uses `navascript_number_index` across the full `int64_t` range,
  with bounds checks and negative-relative slicing.
- **Consequences:** Memory management no longer depends on stack scanning,
  register conventions or pointer false positives; optimized and unoptimized
  native builds are covered by explicit and automatic collection tests.
  Runtime C functions that allocate more than one block must keep intermediate
  values in registered root cells; current runtime functions allocate at most
  one block per call path. Collection remains non-generational, non-moving and
  stop-the-world, with no weak references or finalizers. Runtime allocation
  failures remain fatal.

---

## ADR-0037 — Audit fixes: value printing, truthiness, number formatting, top-level statements and parenthesised types

- **Date:** 2026-12-15
- **Status:** Accepted
- **Context:** A code-first audit (every source file read, each suspected gap
  confirmed with a failing program before changing behaviour) found several
  defects. `console.log` on arrays/objects passed the raw pointer to the
  C-string overload and printed heap bytes; `any`/mixed-union values were
  rejected by `console.log` and conditionals despite being accepted by the
  checker; string conditions treated `""` as truthy; exponent float literals
  such as `1e-7` emitted LLVM-unparseable constants; `1e-07`-style output and
  15-digit rounding diverged from JavaScript number formatting; top-level
  `if`/blocks were rejected by the parser although the checker and IR already
  lowered program-scope statements; parenthesised types such as
  `(string | null)[]` were rejected; literal indices silently saturated
  through `as i64`; and `char_class` truncated fractional code points.
- **Decision:** Codegen emits a static layout descriptor per `console.log`
  aggregate/tagged argument (element and field types in slot order) and the
  runtime prints arrays/objects recursively from typed slots and header field
  names, rendering cycles as `[Circular]` and function values as
  `[Function]`; tagged boxes print by payload. Truthiness is implemented in
  the runtime (`navascript_truthy` for boxes, `navascript_string_truthy` for
  strings) following JavaScript. Number formatting implements the
  `Number#toString` algorithm (shortest round-trip digits via repeated
  `strtod` checks, positional layout in `[1e-6, 1e21)`, scientific outside
  it). LLVM float literals always carry a decimal point; non-finite constants
  use exact bit patterns. The parser accepts every statement form at program
  scope and treats `(T)` as grouping while `(…) => U` remains a function type.
  Literal indices are range-checked at codegen, `char_class` rejects
  non-integer code points, and `console.log` with no argument remains a
  diagnosed error. Array literals stay homogeneous (diagnosed, not unified),
  consistent with explicit boxing for `any`/unions.
- **Consequences:** The defects above are covered by native tests
  (`examples/console_values.ns`, `examples/top_level_statements.ns`), codegen
  IR assertions and C runtime unit tests. Aggregate printing reads typed
  slots only, so it cannot reinterpret payloads, but values whose static type
  is opaque are still diagnosed rather than guessed. `console.log` remains
  single-argument; multi-argument JavaScript formatting is out of scope.

---

## ADR-0038 — Stack-exhaustion guard by stack-pointer floor

- **Date:** 2026-12-15
- **Status:** Accepted
- **Context:** Deep native recursion overflowed the host stack and crashed
  with SIGSEGV (exit 139, no diagnostic), indistinguishable from an internal
  compiler/runtime fault. A frame-count limit cannot be sound: frame sizes
  vary with locals and root cells, so any fixed depth can still overflow on
  large frames or reject safe programs with small ones.
- **Decision:** Every generated function prologue compares the current stack
  pointer (`navascript_current_sp`) against a floor captured at startup from
  `RLIMIT_STACK` minus a 1 MiB diagnostic margin (`runtime/stack/stack.c`),
  branching to `navascript_stack_overflow` (stderr diagnostic, exit 1) when
  crossed. Comparison is by address, so it is sound for any frame size. The
  runtime is single-threaded on descending-stack targets (ARM64, x86-64); an
  uninitialised floor of 0 disables the check for unit-test binaries with
  their own `main`. Parser nesting was already capped separately
  (`MAX_DEPTH`); this guard covers call recursion.
- **Consequences:** Unbounded recursion is now a diagnosed runtime error in
  debug and release builds (`examples/deep_recursion.ns`). Cost is two calls
  and a compare per function entry; benchmark IR counts rose accordingly
  (150 → 164 total lines, outputs unchanged, median speedup 1.57×). The
  finite-stack assumption (default 8 MiB main-thread stack, `ulimit -s`
  honoured via `getrlimit`) is documented in `runtime/README.md`.

---

## ADR-0039 — Complete the pre-bootstrap language surface

- **Date:** 2026-12-15
- **Status:** Accepted
- **Context:** The language specification still listed unimplemented items
  that belong to the pre-self-hosting language: `switch`, `undefined`,
  overloads, template literals, async arrows, class field initializers,
  nullable optional chaining, unannotated/omitted catch bindings,
  `Promise.resolve`/`.then`/`.catch`, the `Math` object, and bare inferred
  `null` lowering. The directive for this increment was to implement every
  remaining spec item that belongs before Phase 9 (self-hosting), verified
  item by item.
- **Decision:** Implement each item end-to-end (lexer → parser → checker →
  IR → codegen/runtime) with native tests and flip its compatibility corpus
  case from `skip`/`differ` to `match` where one exists. Notable designs:
  `undefined` is a distinct static type over the null pointer (tag 6 when
  boxed; strict `null === undefined` diverges and is documented);
  template literals desugar to concatenation in the parser with a
  nesting-aware lexer mode mirrored in the self-hosted lexer (token kinds
  are append-only to preserve numbering parity); switch reuses the loop
  break stack and gains exhaustive-return analysis; field initializers run
  after `super(...)` in declaration order via explicit-constructor
  injection or a synthetic forwarding constructor; overloads resolve
  against signatures in source order with the implementation's tagged
  parameters receiving boxed arguments (validated for compatibility).
  Two latent bugs found along the way were fixed at the root: class methods
  with array/object parameters lowered to opaque types (checker-resolved
  parameter types now feed class lowering), and void-bodied expression
  arrows emitted a value return.
- **Consequences:** The corpus grows 32 → 35 cases (26 executed: 22 match,
  4 differ; 9 skips). Explicitly *not* implemented, with reasons recorded in
  `COMPATIBILITY.md` §6: decorators (need first-class class values, which
  the static class model does not have), conditional/mapped types (need a
  distributive type-level engine), `Promise.all`/rejection and real async
  (need an event loop — promises here are synchronous values by design),
  virtual dispatch, cross-function unwinding, per-file name scoping, and
  arbitrary-precision bigint (i64 by documented scope). Overload
  signatures cannot be generic and method overloads are diagnosed.

---

## ADR-0040 — Rich standard library surface

- **Date:** 2026-12-18
- **Status:** Accepted
- **Context:** The stdlib builtins were a small self-hosting subset
  (`read_file`, `write_file`, `get_argv`, `str_slice`, `str_index_of`,
  `str_char_code_at`, `str_compare`, `char_class`, array push helpers) plus
  the `Math` object. Real programs need everyday string/array/object
  methods, numeric parsing, and JSON.
- **Decision:** Add a broad stdlib implemented in the C runtime with precise
  checker signatures computed at member-call sites (like `Promise`/`Math`
  interception, whose Ident-based checks run first so receivers are never
  pre-inferred into spurious errors). Strings gain case/trim/search/slice/
  substring/repeat/pad/split/replace/charAt/concat methods (byte-oriented,
  ASCII case mapping — consistent with the existing byte-indexed string
  model); arrays gain includes/indexOf/join/slice/concat/push/reverse/at
  plus callback methods (`map`/`filter`/`forEach`/`some`/`every`/`find`/
  `reduce`) lowered as explicit IR loops; `Object.keys/values/entries`
  read the static field layout; `parseInt`/`parseFloat`/`isNaN`/`isFinite`
  are seeded globals; `JSON.stringify` reuses the descriptor-driven
  printer over a buffer sink, and `JSON.parse` is a recursive-descent
  parser producing tagged boxes (containers under dedicated tags 7/8 so
  they serialize back). Deliberate divergences, all documented: `push`/
  `reverse` return new arrays instead of mutating; callbacks receive only
  the element (plus accumulator for `reduce`, whose initial value is
  required); map/filter accumulation is O(n²); string indexes count bytes;
  `JSON.parse` syntax errors are fatal (like other runtime errors) and
  parsed-object name tables are process-lifetime `malloc` memory.
- **Consequences:** New corpus cases `string_methods`, `array_methods`,
  `json` match Node byte-for-byte (38 cases, 29 executed); examples
  `string_methods.ns`, `array_methods.ns`, `json.ns` plus native tests and
  C unit asserts cover the surface. `Promise.all`, general iterables,
  `Array.prototype` extras (flat/sort with comparator, splice/fill/copyWithin),
  `Date`, `RegExp`, and Node APIs remain unimplemented and diagnosed.

---

## ADR-0041 — Utility surface: typeof, conversions, and everyday helpers

- **Date:** 2026-12-18
- **Status:** Accepted
- **Context:** After ADR-0040's data-structure stdlib, everyday programs
  still lacked basic utilities: type inspection (`typeof`), JS conversion
  globals, `Array.isArray`, char-code construction, `Object.assign`,
  `Date.now`, `Math.random`, stderr output, and small helpers for ranges,
  assertions, sleeping, exiting, and environment access.
- **Decision:** Implement them end-to-end. `typeof` is a real unary
  operator (new token appended at discriminant 85 in both lexers): static
  types fold to string literals, tagged values dispatch through
  `navascript_typeof_tag`, and nullable receivers test null at runtime.
  Conversions follow JavaScript semantics per operand kind, with tagged
  values converting by payload (`reference` values become `NaN`/`"[object]"`).
  `String.fromCharCode`/`fromCodePoint` take a number-array argument rather
  than C varargs — Darwin variadic FP passing from textual LLVM IR proved
  unreliable in probing (doubles read back as zero), so the array ABI is
  used instead. `Object.assign` is non-mutating and target-shaped (extra
  source fields ignored, consistent with fixed-length arrays).
  `Array.isArray` consults the GC pointer map, so only live arrays pass
  (parsed JSON containers are boxed references and report `false`).
  `console.error` mirrors `console.log` onto stderr through the same
  descriptor printer. Utility globals (`range`, `assert`, `sleep`, `exit`,
  `get_env`) are seeded builtins with runtime helpers; `Date.now` and
  statics follow the established Ident-interception pattern.
- **Consequences:** New corpus case `typeof_conversions` matches Node
  (39 cases, 30 executed); examples `typeof_conversions.ns`, `utils.ns`,
  `exit_demo.ns` with native tests (including exit-code and stderr
  assertions); C asserts for `gc_is_array`, `date_now`, `math_random`, and
  char-code construction. Divergences are documented in the spec:
  `Array.isArray` on parsed containers, `String()` of references, and
  non-mutating `Object.assign`.

---

## Template for new decisions

```
## ADR-00NN — Title
- Date:
- Status: Proposed | Accepted | Superseded by ADR-00NN
- Context:
- Decision:
- Consequences:
```
