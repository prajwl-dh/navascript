# NavaScript Runtime ABI

The native backend emits calls into the C runtime sources under `runtime/`:
`navascript_runtime.h` declares the ABI, `navascript_runtime.c` is only the process entry
point, and `memory/`, `bigint/`, `strings/`, `arrays/`, `objects/`, `io/`, `unicode/`, `stack/`, `math/` and
`console/` each implement one concern. This is the contract between `navascript-codegen` and the
runtime; keep both in sync. `navascript-codegen::RUNTIME_FILES` embeds these sources
for the driver's build pipeline.

## Memory (ADR-0033 and ADR-0036, supersedes the GC parts of ADR-0005/0034)

- Growable chunks start at 1 MiB and double up to 64 MiB. Blocks are 16-byte
  aligned, zero-filled and carry a header with a typed layout descriptor:
  `NAVASCRIPT_GC_RAW` leaves (strings, file buffers) are never traced,
  `NAVASCRIPT_GC_ARRAY` blocks trace inline slots when `pointer_slots` is set,
  `NAVASCRIPT_GC_OBJECT` blocks trace fields selected by the static
  `pointer_flags` mask, and `NAVASCRIPT_GC_BOX` blocks trace their payload only
  for reference tags (3 and 4). Code addresses are excluded from closure
  masks.
- Collection is precise non-moving mark-sweep. Compiled functions push a root
  frame of pointers to live pointer cells (`navascript_gc_push_frame`) at entry
  and pop it before every return; parameters, pointer stack slots and pointer
  SSA results are registered that way. A membership hash map validates traced
  candidates so non-heap pointers (stack, static, code or literal addresses)
  are ignored. No raw stack or register words are scanned.
- Collection runs on explicit `collect()` calls and automatically at an
  allocation safe point when bytes allocated since the last collection reach
  `max(8 MiB, 2 * live_bytes)`. The caller roots operands before every
  allocating runtime call. Freed blocks are recycled through a free list inside
  the chunks, with physically adjacent free blocks coalesced during sweep.
  Chunks live for the whole process and are reclaimed by the OS at exit; there
  is no shutdown hook or finalizer pass. Failure to obtain memory prints
  `navascript: out of memory` and exits 1.
- All logical slots are 8 bytes. Boolean slots use one byte inside an 8-byte
  slot; the others store `double`, `int64_t` (bigint) or pointer values.
- Stack exhaustion (ADR-0038): `main` captures a stack floor from
  `RLIMIT_STACK` minus a 1 MiB margin; every generated prologue compares its
  stack pointer against the floor and diagnoses `stack overflow` (exit 1)
  instead of crashing. The check is by address (sound for any frame size),
  assumes a descending main-thread stack (ARM64/x86-64, single-threaded),
  and is disabled while the floor is 0 (unit-test binaries).

## Entry point

- `extern void navascript_main(void)` is called by the C `main` in
  `runtime/navascript_runtime.c`, which calls `navascript_gc_init()` and then
  passes OS `argc`/`argv` to `navascript_init_io` first. The driver always emits a `navascript_main` stub
  that calls the synthetic `__navascript_entry` when top-level statements exist.
- Unit tests compile the individual sources except `navascript_runtime.c` and define
  their own `main`, so no preprocessor guard is needed.

## Functions

| Signature | Purpose |
| --- | --- |
| `void *navascript_alloc(size_t)` | raw leaf allocation (never traced) |
| `void *navascript_gc_alloc(size_t, NavaScriptGcKind, const uint8_t *)` | typed GC block allocation |
| `void navascript_gc_push_frame(void *const *, size_t)` | register a frame's live root cells |
| `void navascript_gc_pop_frame(void)` | unregister the innermost root frame |
| `void navascript_gc_add_global_root(void *)` | register a persistent root cell |
| `void navascript_runtime_error(const char *)` | fatal diagnostic, exit 1 |
| `void navascript_stack_limit_init(void)` | capture the stack floor from `RLIMIT_STACK` |
| `uintptr_t navascript_stack_floor(void)` | current stack floor (0 = guard disabled) |
| `uintptr_t navascript_current_sp(void)` | address of a volatile stack local |
| `void navascript_stack_overflow(void)` | stack-overflow diagnostic, exit 1 (noreturn) |
| `void navascript_gc_init(void)` | initialize collector state |
| `void navascript_init_io(int, char **)` | install OS arguments for `get_argv` |
| `void navascript_collect(void)` | explicit precise mark-sweep |
| `double navascript_live_bytes(void)` | bytes held by live allocations |
| `char *navascript_read_file(const char *)` | read a whole file into a GC raw block |
| `void navascript_write_file(const char *, const char *)` | write a whole file |
| `NavaScriptArray *navascript_get_argv(void)` | process arguments as string array |
| `char *navascript_str_slice(const char *, double, double)` | substring |
| `char *navascript_str_{to_upper,to_lower,trim_both,trim_start,trim_end}(const char *)` | ASCII case mapping and trimming |
| `i32 navascript_str_{includes,starts_with,ends_with}(const char *, const char *, double)` | position-aware search predicates |
| `double navascript_str_index_of_from(const char *, const char *, double)` | indexOf with from-position |
| `char *navascript_str_{substring,repeat,pad_start,pad_end,replace,replace_all,char_at}(...)` | JavaScript string operations (byte indexes) |
| `NavaScriptArray *navascript_str_split(const char *, const char *)` | string split into a string array |
| `double navascript_parse_{int,float}(const char *)`, `i32 navascript_is_{nan,finite}(double)` | numeric conversion globals |
| `double navascript_str_index_of(const char *, const char *)` | substring search |
| `double navascript_str_char_code_at(const char *, double)` | byte at index (-1 if absent) |
| `double navascript_str_compare(const char *, const char *)` | lexicographic ordering |
| `double navascript_char_class(double)` | Unicode flags: 1 whitespace, 2 alphabetic, 4 numeric |
| `int64_t navascript_number_index(double)` | validated array/string index |
| `NavaScriptArray *navascript_array_push_number(NavaScriptArray *, double)` | grown number array |
| `NavaScriptArray *navascript_array_push_string(NavaScriptArray *, const char *)` | grown string array |
| `NavaScriptValue *navascript_box_{number,bigint,bool,string,ref,undefined,null}(value)` | tagged `any` value |
| `double navascript_as_number(NavaScriptValue *)` | checked number unbox |
| `i64 navascript_as_bigint(NavaScriptValue *)` | checked bigint unbox |
| `i32 navascript_as_bool(NavaScriptValue *)` | checked boolean unbox |
| `const char *navascript_as_string(NavaScriptValue *)` | checked string unbox |
| `double navascript_tag_of(NavaScriptValue *)` | runtime tag (0 number, 1 bigint, 2 boolean, 3 string, 4 reference, 5 null, 6 undefined) |
| `i32 navascript_dynamic_equals(NavaScriptValue *, NavaScriptValue *)` | strict tagged equality (tag + payload; NaN unequal) |
| `double navascript_math_max(double, double)` / `navascript_math_min` | NaN-propagating extrema for `Math.max`/`Math.min` |
| `double navascript_math_round(double)` | JavaScript `Math.round` (half toward positive infinity) |
| `i32 navascript_truthy(NavaScriptValue *)` | JavaScript truthiness of a tagged value |
| `void navascript_format_number(double, char *, size_t)` | JS-like number formatting |
| `char *navascript_number_to_string(double)` | numeric coercion for `+` |
| `i64 navascript_bigint_div(i64, i64)` | checked bigint division (zero/overflow diagnosed) |
| `i64 navascript_bigint_mod(i64, i64)` | checked bigint modulo (zero divisor diagnosed) |
| `i64 navascript_bigint_pow(i64, i64)` | checked bigint power (negative exponent/overflow diagnosed) |
| `char *navascript_string_concat(const char *, const char *)` | string concatenation |
| `i32 navascript_string_truthy(const char *)` | JavaScript truthiness of a string (null/empty are falsy) |
| `i32 navascript_string_equals(const char *, const char *)` | string content equality |
| `i64 navascript_string_length(const char *)` | byte length |
| `char *navascript_string_char_at(const char *, i64)` | single-character string |
| `ptr navascript_array_new(i64, i32)` | allocate an array of 8-byte slots with a pointer-slot flag |
| `navascript_array_set_{f64,i64,bool,ptr}(ptr, i64, value)` | bounds-checked slot write |
| `navascript_array_get_{f64,i64,bool,ptr}(ptr, i64)` | bounds-checked slot read |
| `i64 navascript_array_length(ptr)` | array length |
| `char *navascript_array_join_{f64,i64,bool,ptr}(ptr, const char *)` | typed join |
| `ptr navascript_array_{slice,concat,reverse}(...)` | generic slot-copying array transforms |
| `ptr navascript_array_push_{i64,bool}(ptr, value)` | grown arrays (number/string variants live in `io/`) |
| `i32/double navascript_array_{includes,index_of}_{f64,i64,bool,ptr,str}(...)` | typed search (`ptr` = identity, `str` = content) |
| `ptr navascript_object_new(i64, ptr, ptr)` | object with NUL-separated field-name table and pointer mask |
| `navascript_object_set_{f64,i64,bool,ptr}(ptr, i64, value)` | bounds-checked field write |
| `navascript_object_get_{f64,i64,bool,ptr}(ptr, i64)` | bounds-checked field read |
| `navascript_console_log_{f64,i64,bool,str}(value)` | stdout printing of scalar values |
| `void navascript_console_log_value(void *, const char *)` | descriptor-driven printing of arrays, objects, functions and tagged values (ADR-0037) |
| `char *navascript_json_stringify(void *, const char *)` | compact JSON serialization over the descriptor printer (ADR-0040) |
| `NavaScriptValue *navascript_json_parse(const char *)` | JSON text to tagged boxes (containers under tags 7/8; fatal on syntax errors) |
| `const char *navascript_typeof_tag(double)` | JavaScript `typeof` name for a runtime tag |
| `char *navascript_dynamic_to_string(NavaScriptValue *)`, `double navascript_dynamic_to_number(NavaScriptValue *)` | `String(any)` / `Number(any)` conversions |
| `int navascript_gc_is_array(void *)` | live GC array-block check for `Array.isArray` |
| `char *navascript_str_from_codes(NavaScriptArray *, int64_t)` | `String.fromCharCode` (mode 0) / `fromCodePoint` (mode 1) |
| `double navascript_date_now(void)`, `double navascript_math_random(void)` | epoch milliseconds; uniform [0,1) |
| `void navascript_{assert,sleep,exit}(...)`, `char *navascript_get_env(const char *)` | utility globals (`assert` is fatal on failure) |
| `void navascript_console_error_{f64,i64,bool,str,value}(...)` | `console.error` stderr counterparts |

Field names are stored for future reflection/debugging; field access by the
compiler uses the index in the inferred type's sorted field list. Bounds are
checked on every access.

## Tests

`tests/runtime/runtime_test.c` is compiled by `clang` at `-O0` and `-O2` and
run by `tests/runtime/runtime.rs`; it covers 16-byte alignment, strings,
number coercion and JavaScript number formatting, truthiness, stdlib string/array helpers, substring/char-code bounds, array/object slot access
(including bigint slots), bigint div/mod/pow, cross-slot isolation, typed
tracing through isolated array/object/box/chain edges, ignored non-heap
pointers, cycles, nested frames, global roots, adjacent-free coalescing and
automatic collection under allocation pressure. Native tests in
`tests/driver/native.rs` exercise the
same guarantees through `examples/gc.ns`, `examples/gc_pressure.ns` and
`examples/gc_stress.ns`, including `--release` LLVM `O3` builds.
