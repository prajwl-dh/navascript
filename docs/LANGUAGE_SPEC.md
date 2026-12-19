# NavaScript — Language Specification (living document)

NavaScript uses TypeScript syntax. This document describes the **supported subset**
and the intent to grow toward broad compatibility. Status values mirror
`docs/COMPATIBILITY.md`: `[x]` supported/tested, `[~]` partial, `[ ]` planned.

> Full TypeScript compatibility is a long-term target. The Phase 7 compatibility
> suite (`tests/compatibility/corpus/`, report in `docs/COMPATIBILITY_REPORT.md`)
> measures a representative subset: 30 executed cases pass (26 matches and 4
> documented divergences); 9 unsupported cases are skipped. Do not claim
> compatibility beyond what that report and `COMPATIBILITY.md` prove.

## 1. Source files

- `.ns` is the source extension for NavaScript programs. A JSX-like `.nsx`
   extension is planned for a later phase.
- One module per file; the driver resolves the import graph from the entry file
  and compiles all modules as one program (Phase 6, ADR-0026). Names share a
  module-wide namespace.
- Encoding: UTF-8.

## 2. Lexical structure

- [x] Keywords: `let`, `const`, `var`, `function`, `return`, `if`, `else`,
  `true`, `false`, `null`, `any`, `void`, `type`, `interface`, `import`, `export`,
  `class`, `extends`, `new`, `this`, `super`, `while`, `do`, `for`, `break`,
  `continue`, `throw`, `try`, `catch`, `finally`, `async`, `await`, `switch`,
  `case`, `default`.
- `of` in `for-of` and `from` in imports are contextual, not keywords.
  Reserved words are legal property names after `.`/`?.` and in object
  literals (`p.catch`, `{ catch: 1 }`).
- [x] Identifiers: Unicode letters, `_`, `$`, then alphanumeric/`_`/`$`.
- [x] Numeric literals: decimal integers and floats (including exponents),
  hex (`0x`), binary (`0b`) and octal (`0o`) integers, and `_` separators.
- [x] Bigint literals (`123n`, `0xffn`, `1_000n`) — Phase 6; decoded to a signed
  64-bit value. Out-of-range literals and a `n` suffix on a fractional/exponent
  form are diagnostics; a suffix that starts a longer identifier (`123nfoo`) is
  not treated as a bigint.
- [x] String literals: single and double quotes with `\n`, `\t`, `\r`, `\0`,
  `\\`, `\"`, `\'`, `\xNN`, `\uNNNN` and `\u{...}` escapes.
- [x] Template literals (ADR-0039): backtick strings with `${expr}`
  substitutions (arbitrarily nestable), desugared to string concatenation at
  parse time, so numeric interpolation coerces like `+`. Unterminated
  templates and empty substitutions are diagnosed.
- [x] Operators: arithmetic (`+ - * / % **`), comparison (`== === != !== < <=
  >= >`), logical (`&& ||`), unary (`! - + ++ --`), assignment (`=`), compound
  assignment (`+= -= *= /= %=`), ternary (`?:`), and `=>` in function *type
  annotations* and arrow expressions.
- [x] Optional chaining (`a?.b`, `a?.[i]`) — Phase 6; nullable receivers
  (`T | null`) are accepted (ADR-0039): the null path yields `undefined`
  (tagged, for scalar and reference results alike) and the value path boxes
  into the same tagged union. Non-optional access on a nullable receiver is
  still diagnosed; narrowing on `b != null` also works (ADR-0025).
- [x] Optional calls (`a?.()`) — Phase 6; parsed and type-checked for callability
  and arity. Named callees lower as direct calls; function values lower as
  indirect calls (ADR-0027). No null branch is emitted because NavaScript has no
  nullable callable values (ADR-0020).
- [x] Comments: `//` and `/* */`.
- [x] Every token carries byte offsets; diagnostics derive 1-based line and
  column from them.

## 3. Types

### Primitives (Phase 2, native values in Phase 4)
- [x] `number` — 64-bit floating point (ADR-0006); emitted as LLVM `double`.
- [~] `bigint` — Phase 6; signed 64-bit integer emitted as LLVM `i64`.
  Arithmetic requires two bigints (mixing with `number` is diagnosed);
  `+ - *` wrap on overflow while div/mod/pow are checked. Arbitrary precision
  is out of scope.
- [x] `boolean` — emitted as LLVM `i1`; prints `true`/`false`.
- [x] `string` — NUL-terminated GC-managed buffers (Phase 5); literals, `+`,
  `length`, indexing and equality work natively.
- [x] `void`
- [x] `null` — type-checks, prints as `null`, and a bare inferred `null`
  (`let x = null`) lowers natively (ADR-0039); usable as the null member of a
  nullable reference union (`string | null`), where narrowing observes it.
- [x] `undefined` (ADR-0039) — a shadowable literal with its own type;
  prints `undefined`, is falsy, and boxes via `to_any_undefined()` (tag 6).
  It shares the null-pointer representation, so `null === undefined` and
  `undefined === null` evaluate `true` here (JavaScript: `false` for strict
  equality; loose `==` is `true` in both). Optional chaining on a nullable
  receiver yields it.

### Composites (Phase 2 type checking; native layout in Phase 5)
- [x] Arrays `T[]` — type-checked; native literals, indexing, assignment and
  `length` work (Phase 5).
- [x] Object types `{ x: number }` — type-checked with structural field checks;
  native field layout works (Phase 5).
- [x] Function signatures `(a: number) => string` — type-checked; arity and
  argument types checked at calls. Function types are first-class values
  (ADR-0027): they may be stored in variables, arrays and object fields,
  passed as arguments and returned; `console.log` of a function value prints
  `[Function]` (ADR-0037). Parenthesised types group as in TypeScript, so
  `(string | null)[]` and nested function types such as
  `((number) => number)[]` parse directly (ADR-0037).
- [x] Type aliases `type Foo = ...`, including chains and cycle diagnostics.
- [x] Interfaces `interface Foo { ... }`, with structural field checking.

### Advanced (Phase 6+)
- [x] Generics (Phase 6) — generic functions (`function id<T>(x: T): T`) and
  interfaces (`interface Box<T> { value: T; }`). Type arguments are inferred
  from call arguments or written explicitly (`id<number>(1)`); each distinct
  instantiation is lowered to a monomorphized native function (ADR-0023).
  Generic type aliases and constraints are not supported.
- [x] Classes and inheritance (Phase 6) — `class C extends B` with fields,
  constructors, methods, `new C(...)`, `this` and `super(...)`. Inherited fields
  use a stable base-first layout and inherited constructors/methods are
  available (ADR-0024). Dispatch is static (no virtual methods). Field
  initializers are supported (ADR-0039): they run per instance in declaration
  order after `super(...)` in derived classes and before the constructor
  body; constructor parameters are not in scope inside them, and a field
  without an annotation takes its initializer's type.
- [x] Structural typing (Phase 6) — union/intersection-aware assignability,
   optional properties, and merged layouts for interfaces and class instances.
- [x] Union / intersection types (Phase 6) — `A | B` and `A & B` with nullable
   reference unions (`T | null`), control-flow narrowing on null tests in
   `if`/`while`/`&&`/`||`, and merged object layouts (ADR-0025). Mixed
   representations such as `number | string` use tagged values with explicit
   conversions (ADR-0034).
- [x] Optional properties (`field?: T`) (Phase 6) — may be omitted from object
   literals; omitted reference fields are initialized to null and scalar ones
   to zero. Optional *parameters* remain unsupported.
- [x] Overloads (ADR-0039) — function overload signatures
  (`function f(x: string): string;`) plus exactly one implementation;
  calls resolve against signatures in source order (no match is diagnosed),
  the implementation signature must accept every overload, and arguments
  box into a tagged `any`/union implementation parameter at call sites.
  Generic signatures and method overloads are diagnosed as unsupported.
- [~] `any` — tagged value with explicit `to_any_*` / `as_*` conversions and
   no automatic narrowing (ADR-0034); `unknown` is an inference fallback only
- [ ] Decorators (deferred)
- [ ] Conditional / mapped types (long-term)

## 4. Expressions

- [x] Literals (number, bigint, string, template, boolean, null, undefined),
  identifiers
- [x] Binary/unary operators with TypeScript precedence
- [x] Function calls (named functions lower as direct calls; function values
  lower as indirect calls — ADR-0027)
- [x] Member access `obj.prop` (parsed, type-checked, lowered; native field
  layout works — Phase 5)
- [x] Array indexing `arr[i]` (parsed, type-checked; native indexing works — Phase 5)
- [x] Optional member/index access `a?.b` / `a?.[i]` (Phase 6; reference-typed
  results only)
- [x] Optional calls `a?.()` (Phase 6; direct or indirect depending on the
  callee — see above)
- [x] `new C(...)`, `this` and `super(...)` (Phase 6; inside class members)
- [x] Object literals (parsed, type-checked; native layout works — Phase 5)
- [x] Arrow functions (Phase 6) — `x => expr`, `(a, b) => expr`,
  `(a: T): R => { ... }`; any expression position, with annotated parameters.
  Unannotated shorthand arrows are diagnosed by the checker.
- [x] `await promise` (Phase 6; ADR-0029) — unwraps a promise synchronously in
  an async function or at program scope; `await` in a non-async function is
  diagnosed.
- [x] `typeof expr` (ADR-0041) — yields the JavaScript type name (`"number"`,
  `"string"`, `"boolean"`, `"bigint"`, `"object"` for arrays/objects/`null`,
  `"function"`, `"undefined"`); tagged values dispatch on their runtime tag
  and nullable receivers test null at runtime.
- [x] Closures / captured environments (Phase 6; ADR-0027) — captured bindings
  are shared cells, so closures observe assignments in the enclosing frame and
  vice versa; nested closures share the same cell. `this` is captured by value.
- [x] Template literals — see §2 (ADR-0039)
- [x] Ternary `cond ? a : b` (Phase 6)
- [x] Exponentiation `a ** b` (right-associative, Phase 6)
- [x] Compound assignment (`+=`, `-=`, `*=`, `/=`, `%=`) and `++`/`--`
  (prefix and postfix, Phase 6)

## 5. Statements

- [x] Variable declarations (`let`, `const`, `var`)
- [x] Expression statements
- [x] Statements at program scope — `if`, loops, `try`, blocks and the other
  statement forms may appear at top level and run in order in the synthetic
  entry function (ADR-0037); declarations and expression items behave as
  before.
- [x] Blocks and lexical scope (checked by the type checker)
- [x] `if` / `else`, including unbraced single-statement branches
- [x] `return`
- [x] `while`, `do-while`, C-style `for` (`init; condition; update`) and
  `for-of` over arrays and strings (Phase 6). Both `for (let x of xs)` and
  `for (x of xs)` are accepted. `break` and `continue` exit/skip the innermost
  loop; `continue` in a C-style `for` runs the update expression. Iteration over
  other iterables is not implemented.
- [x] `throw` / `try` / `catch` / `finally` (Phase 6; ADR-0028) — `throw expr;`
  and `try { ... } catch [(e [: T])] { ... } [finally { ... }]`; same-function
  handling with ordinary IR branches, nested try and optional finally. The
  catch annotation is optional (ADR-0039): an unannotated binding's type is
  the union of thrown types (mixed unions box at the throw site), and the
  binding itself may be omitted (`catch { ... }`). Cross-function throws,
  `return`/`break`/`continue` out of protected regions and `throw` in
  catch/finally are diagnosed.
- [x] `switch` (ADR-0039) — `switch (disc) { case v: ... default: ... }` with
  strict-equality dispatch in source order, fallthrough, `break` (exits the
  switch), and `continue` targeting an enclosing loop. Case types must be
  comparable with the discriminant (null/undefined pairings allowed); all
  clause bodies share one scope. An exhaustive switch (has `default`, every
  clause returns/throws, no `break`) satisfies a function's return
  obligation. Equality narrowing of the discriminant inside a clause is not
  performed.

## 6. Functions

- [x] Named function declarations (emitted as native functions)
- [x] Parameters and return type annotations
- [x] Inference for return types
- [x] Generic functions with inferred or explicit type arguments (Phase 6)
- [x] Recursion — the fibonacci acceptance program runs natively
- [x] Nested functions / closures (Phase 6; ADR-0027) — arrows capture shared
  bindings from enclosing functions; `examples/closures.ns` runs natively.
- [x] Higher-order functions (Phase 6; ADR-0027) — function values pass through
  parameters, returns, arrays and object fields and are called via an indirect
  ABI. Recursive self-capture of an arrow binding is unsupported; use a named
  function.
- [x] Async functions and promises (ADR-0029/0039) — `async function` and
  async arrows return `Promise<T>`, `await` unwraps it. Promises are
  synchronous values: no suspension or event loop, and no `Promise.all`.
  `Promise.resolve(v)` (with flattening), `p.then(cb)` and `p.catch(cb)`
  (pass-through: promises never reject) are supported. Async methods are
  diagnosed.

## 7. Modules

- [x] `import { name } from "./path"` and `export <declaration>` (Phase 6).
   `from` is contextual, and imported names must be exported.
- [~] Module resolution rules compatible with TypeScript where practical —
   Phase 6 resolves relative paths and extensionless `.ns` specifiers from the
   entry file, deduplicates visited files and handles cycles; `.d.ts`, package
   resolution and per-file namespaces are not implemented (ADR-0026).
- [~] JavaScript interop — the `Math` object (`max`, `min`, `abs`, `floor`,
  `ceil`, `round`, `sqrt`, `pow`) with JavaScript semantics (ADR-0039) and
  the documented stdlib builtins; broader Node.js interop remains deferred
  (see `COMPATIBILITY.md` §6).

## 8. Runtime semantics

- [x] Memory management: precise non-moving mark-sweep GC with typed root
  frames and automatic collection at allocation pressure, plus explicit
  `collect()`/`live_bytes()` (ADR-0036); collection is not generational or
  compacting.
- [x] Stack exhaustion: every function prologue compares the stack pointer
  against an `RLIMIT_STACK`-derived floor; crossing it prints
  `navascript: stack overflow (deep recursion?)` and exits 1 instead of
  crashing (ADR-0038). Main-thread, descending stacks only (ARM64/x86-64);
  allocation failure is likewise fatal (`navascript: out of memory`).
- [x] Strings: NUL-terminated GC-managed buffers; literals, concatenation, `length`,
  indexing and equality work natively.
- [x] String methods (ADR-0040): `toUpperCase`, `toLowerCase` (ASCII-only
  case mapping), `trim`/`trimStart`/`trimEnd`, `includes`, `startsWith`,
  `endsWith`, `indexOf`, `slice`, `substring`, `repeat`, `padStart`,
  `padEnd`, `split`, `replace`, `replaceAll`, `charAt` (empty string out of
  range, as in JavaScript), `concat` (string/number arguments). Indexes
  count bytes, like `length` and indexing. Negative/out-of-range counts for
  `repeat` are fatal runtime errors.
- [x] Arrays and objects at runtime: typed slot accessors with bounds and field
  validation; fatal diagnostics on invalid access.
- [x] Array methods (ADR-0040): `includes`, `indexOf`, `join`, `slice`,
  `concat`, `push`, `reverse`, `at` (negative from end, `undefined` out of
  range), and callback methods `map`, `filter`, `forEach`, `some`, `every`,
  `find`, `reduce` (initial value required; callbacks declare exactly the
  element — plus accumulator for `reduce` — parameters and receive only
  those). Deliberate divergences: `push`/`reverse` return **new** arrays
  leaving the original unchanged (arrays are fixed-length), and
  `map`/`filter`/`push` accumulate by copying (O(n²) total).
- [x] Object utilities (ADR-0040): `Object.keys` (field names in sorted
  layout order), `Object.values` (boxed `any[]`), `Object.entries`
  (boxed `[key, value]` pairs).
- [x] JSON (ADR-0040): `JSON.stringify(value)` — descriptor-typed compact
  serialization with string escaping; `NaN`/`Infinity`, functions and
  `undefined` become `null`, circular structures are fatal runtime errors.
  `JSON.parse(text)` returns `any`: scalars as tagged values, containers as
  boxed arrays/objects of tagged values (serializable back via
  `JSON.stringify`); syntax errors are fatal runtime errors.
- [x] Numeric globals (ADR-0040): `parseInt` (decimal/0x-prefix, trailing
  junk ignored, `NaN` when no digits), `parseFloat` (prefix parse), `isNaN`,
  `isFinite` — numeric arguments only.
- [x] Conversions and utilities (ADR-0041): `Number(x)`, `String(x)`,
  `Boolean(x)` with JavaScript conversion semantics for primitives (booleans
  via truthiness, strings via full-string parse, `null`→0/`"null"`,
  `undefined`→`NaN`/`"undefined"`, tagged values by payload);
  `Array.isArray` (live GC arrays only — parsed JSON containers report
  `false`); `String.fromCharCode` (UTF-16 code units) and
  `String.fromCodePoint` (range-checked); `Object.assign` (new target-shaped
  object, overlapping fields only); `Date.now()` (epoch milliseconds);
  `Math.random()` ([0,1) from the OS RNG); `console.error` (stderr twin of
  `console.log`); and utility globals `range(count)` (number array),
  `assert(cond, message)` (fatal diagnostic on failure), `sleep(ms)`
  (blocking), `exit(code)` (process status, low byte), `get_env(name)`
  (string or `null`). All are shadowable by user declarations where the
  `Math`/`Promise` interception pattern applies.
- [x] Closures (Phase 6, ADR-0027) — function values are runtime objects with
  a code pointer and captured bindings; closures receive the object as a hidden
  parameter and use the typed object slot accessors. Allocations live in the
  GC-managed heap and are traced through closure field masks.
- [x] Promises (Phase 6, ADR-0029) — one-slot runtime objects produced by
   `async function`; `Promise<void>` lowers to `void`. No runtime scheduler.
- [x] Exceptions (Phase 6, ADR-0028) — same-function `throw`/`try`/`catch`/
  `finally` work natively; the catch type constrains thrown values. Runtime
  bounds/field errors still terminate the process (they are not catchable).
- [x] `console.log` — numbers (JavaScript `Number#toString` layout),
  booleans, strings and bigints print natively; arrays print as
  `[1, 2]`, objects as `{x: 1}`, tagged `any` values by payload, and
  function values as `[Function]` (ADR-0037). It takes exactly one argument;
  calling it with none is a compile-time error. Condition truthiness follows
  JavaScript for every supported type: `0`, `NaN`, `0n`, `""`, `false` and
  `null` are falsy, everything else (including empty arrays and objects) is
  truthy. Array literals must be homogeneous — mixed elements are diagnosed
  rather than unified, matching the explicit-boxing model for `any`/unions.

## 9. First acceptance program

```typescript
function fibonacci(n: number): number {
    if (n <= 1) {
        return n;
    }
    return fibonacci(n - 1) + fibonacci(n - 2);
}

console.log(fibonacci(10)); // prints 55
```

Required behavior: read `.ns` → parse → type-check → NavaScript IR → LLVM IR →
native macOS executable → run → print `55`. No Node.js or JavaScript runtime.

**Status (Phase 4):** achieved and covered by `tests/driver/native.rs`. The
same fixture also parses (Phase 1), type-checks (Phase 2) and lowers to verified
IR (Phase 3).

## 10. Explicit non-goals (initial phases)

- DOM/browser APIs.
- Node.js module ecosystem compatibility beyond documented interop.
- Full `lib.d.ts`.
- JSX/TSX rendering.
- Dynamic `eval`.
