//! Tests for NavaScript IR → backend IR translation.

use navascript_codegen::generate;
use navascript_ir::lower;
use navascript_parser::parse;
use navascript_typechecker::check;

const TRIPLE: &str = "arm64-apple-darwin23.0.0";

fn generate_source(source: &str) -> String {
    let parsed = parse(source);
    assert!(!parsed.diagnostics.has_errors());
    let typed = check(&parsed.program, source);
    assert!(
        !typed.diagnostics.has_errors(),
        "{}",
        typed.diagnostics.render(source)
    );
    let lowered = lower(&parsed.program, &typed.typed, source);
    assert!(
        !lowered.diagnostics.has_errors(),
        "{}",
        lowered.diagnostics.render(source)
    );
    generate(&lowered.module, TRIPLE).expect("code generation")
}

#[test]
fn emits_target_triple_and_runtime_declaration() {
    let ir = generate_source("let x = 1;");
    assert!(
        ir.contains("target triple = \"arm64-apple-darwin23.0.0\""),
        "{ir}"
    );
    assert!(
        ir.contains("declare void @navascript_console_log_f64(double)"),
        "{ir}"
    );
    assert!(
        ir.contains("declare void @navascript_console_log_bool(i32)"),
        "{ir}"
    );
}

#[test]
fn emits_functions_with_mangled_names() {
    let source = include_str!("../../examples/fibonacci.ns");
    let ir = generate_source(source);
    assert!(
        ir.contains("define double @navascript_fibonacci(double %p0)"),
        "{ir}"
    );
    assert!(ir.contains("define void @navascript_main()"), "{ir}");
    assert!(
        ir.contains("call double @navascript_fibonacci(double"),
        "{ir}"
    );
    assert!(
        ir.contains("call void @navascript_console_log_f64(double"),
        "{ir}"
    );
}

#[test]
fn emits_floating_point_arithmetic_and_branches() {
    let ir =
        generate_source("function f(n: number): number { if (n <= 1) return n; return n - 1; }");
    assert!(ir.contains("fcmp ole double"), "{ir}");
    assert!(ir.contains("fsub double"), "{ir}");
    assert!(ir.contains("br i1"), "{ir}");
}

#[test]
fn emits_a_main_stub_when_the_module_has_no_top_level_items() {
    let ir = generate_source("function f(): number { return 1; }");
    assert!(ir.contains("define void @navascript_main()"), "{ir}");
}

#[test]
fn emits_string_literals_as_llvm_globals() {
    let ir = generate_source("console.log(\"hello\");");
    assert!(ir.contains("c\"hello\\00\""), "{ir}");
    assert!(
        ir.contains("call void @navascript_console_log_str(ptr @g0)"),
        "{ir}"
    );
}

#[test]
fn emits_llvm_pow_for_exponentiation() {
    let ir = generate_source("let p = 2 ** 3;");
    assert!(
        ir.contains("declare double @llvm.pow.f64(double, double)"),
        "{ir}"
    );
    assert!(ir.contains("call double @llvm.pow.f64(double"), "{ir}");
}

#[test]
fn emits_back_edges_for_loops() {
    let ir = generate_source("let i = 0; while (i < 3) { i = i + 1; }");
    let back_edges = ir.matches("br label %bb1").count();
    assert!(back_edges >= 2, "expected entry and back edge to bb1: {ir}");
}

#[test]
fn emits_runtime_calls_for_collections() {
    let ir = generate_source(
        "let xs: number[] = [1, 2]; console.log(xs[0]); let p = { x: 1 }; console.log(p.x);",
    );
    assert!(
        ir.contains("call ptr @navascript_array_new(i64 2, i32 0)"),
        "{ir}"
    );
    assert!(ir.contains("call double @navascript_array_get_f64"), "{ir}");
    assert!(ir.contains("call ptr @navascript_object_new(i64 1"), "{ir}");
    assert!(
        ir.contains("call double @navascript_object_get_f64"),
        "{ir}"
    );
}

#[test]
fn emits_bigint_constants_and_integer_arithmetic() {
    let ir = generate_source("console.log(123n + 1n); console.log(2n ** 8n);");
    assert!(
        ir.contains("declare void @navascript_console_log_i64(i64)"),
        "{ir}"
    );
    assert!(ir.contains("add i64 123, 1"), "{ir}");
    assert!(
        ir.contains("call i64 @navascript_bigint_pow(i64 2, i64 8)"),
        "{ir}"
    );
    assert!(
        ir.contains("call void @navascript_console_log_i64(i64"),
        "{ir}"
    );
}

#[test]
fn emits_bigint_collection_slots() {
    let ir =
        generate_source("let xs = [1n]; console.log(xs[0]); let p = { v: 2n }; console.log(p.v);");
    assert!(ir.contains("call void @navascript_array_set_i64"), "{ir}");
    assert!(ir.contains("call i64 @navascript_array_get_i64"), "{ir}");
    assert!(ir.contains("call void @navascript_object_set_i64"), "{ir}");
    assert!(ir.contains("call i64 @navascript_object_get_i64"), "{ir}");
}

#[test]
fn emits_pointer_null_comparisons_for_nullable_refs() {
    let ir = generate_source(
        "function f(x: string | null): number { if (x != null) { return x.length; } return 0; }",
    );
    assert!(ir.contains("icmp eq ptr"), "{ir}");
    assert!(ir.contains("xor i1"), "{ir}");
}

#[test]
fn emits_class_methods_as_named_functions() {
    let ir = generate_source(
        "class A { n: number; constructor(n: number) { this.n = n; } value(): number { return this.n; } } let a = new A(2); console.log(a.value());",
    );
    assert!(
        ir.contains("define void @navascript_A__ctor(ptr %p0, double %p1)"),
        "{ir}"
    );
    assert!(
        ir.contains("define double @navascript_A_value(ptr %p0)"),
        "{ir}"
    );
    assert!(ir.contains("call double @navascript_A_value(ptr"), "{ir}");
}

#[test]
fn emits_monomorphized_generic_functions() {
    let ir = generate_source(
        "function id<T>(value: T): T { return value; } console.log(id(1)); console.log(id(\"s\"));",
    );
    assert!(
        ir.contains("define double @navascript_id__number(double %p0)"),
        "{ir}"
    );
    assert!(
        ir.contains("define ptr @navascript_id__string(ptr %p0)"),
        "{ir}"
    );
    assert!(
        ir.contains("call double @navascript_id__number(double"),
        "{ir}"
    );
    assert!(ir.contains("call ptr @navascript_id__string(ptr"), "{ir}");
}

#[test]
fn emits_promise_objects_for_async_functions_and_await() {
    let ir = generate_source(
        "async function double(n: number): number { return n * 2; } console.log(await double(3));",
    );
    assert!(
        ir.contains("define ptr @navascript_double(double %p0)"),
        "{ir}"
    );
    assert!(ir.contains("navascript_object_new"), "{ir}");
    assert!(ir.contains("navascript_object_set_f64"), "{ir}");
    assert!(ir.contains("navascript_object_get_f64"), "{ir}");
}

#[test]
fn emits_indirect_calls_for_function_values() {
    let ir = generate_source(
        "function apply(f: (n: number) => number, n: number): number { return f(n); } let g = (x: number): number => x + 1; console.log(apply(g, 4));",
    );
    assert!(ir.contains("bitcast ptr %code"), "{ir}");
    assert!(ir.contains("call double %fpcode"), "{ir}");
    assert!(ir.contains("call void @navascript_object_set_ptr"), "{ir}");
    assert!(
        ir.contains("define double @navascript___navascript_arrow_0("),
        "{ir}"
    );
}

#[test]
fn emits_optional_calls_as_direct_calls() {
    let ir = generate_source("function f(x: number): number { return x; } console.log(f?.(1));");
    assert!(ir.contains("call double @navascript_f(double"), "{ir}");
}

#[test]
fn emits_precise_root_frames_for_pointer_values() {
    let ir = generate_source(
        "function keep(s: string, n: number): string { let copy = s + \"!\"; collect(); return copy; } console.log(keep(\"hi\", 1));",
    );
    assert!(
        ir.contains("call void @navascript_gc_push_frame(ptr %gc_cells, i64"),
        "{ir}"
    );
    assert!(ir.contains("call void @navascript_gc_pop_frame()"), "{ir}");
    assert!(ir.contains("%gcp0 = alloca ptr"), "{ir}");
    assert!(ir.contains("store ptr %p0, ptr %gcp0"), "{ir}");
    assert!(!ir.contains("%gcp1"), "{ir}");
    assert!(ir.contains("store ptr %v"), "{ir}");
}

#[test]
fn emits_typed_pointer_masks_for_objects_and_closures() {
    let ir = generate_source(
        "function make(prefix: string): () => string { let local: string = prefix + \"!\"; return (): string => local; } console.log(make(\"x\")());",
    );
    assert!(ir.contains("c\"__code\\00local\\00\""), "{ir}");
    assert!(ir.contains("c\"\\00\\01\""), "{ir}");
    assert!(ir.contains("c\"__value\\00\""), "{ir}");
}

#[test]
fn emits_pointer_slot_flag_for_pointer_arrays() {
    let ir = generate_source("let words: string[] = [\"a\"]; console.log(words[0]);");
    assert!(
        ir.contains("call ptr @navascript_array_new(i64 1, i32 1)"),
        "{ir}"
    );
}

#[test]
fn roots_pointer_slots_and_pops_before_every_return() {
    let ir = generate_source(
        "function label(): string { let text = \"a\" + \"b\"; collect(); return text; } console.log(label());",
    );
    assert!(ir.contains("%s0 = alloca ptr"), "{ir}");
    assert!(ir.contains("store ptr null, ptr %s0"), "{ir}");
    assert!(ir.contains("store ptr %s0, ptr %gc_cell"), "{ir}");
    let push = ir
        .find("call void @navascript_gc_push_frame")
        .expect("push_frame");
    let pop = ir
        .find("call void @navascript_gc_pop_frame()")
        .expect("pop_frame");
    let ret = ir.find("ret ptr %v").expect("return");
    assert!(push < pop && pop < ret, "{ir}");
}

#[test]
fn emits_scalar_array_flag_and_mixed_object_pointer_mask() {
    let ir = generate_source(
        "let numbers: number[] = [1]; let mixed = { text: \"a\", count: 1, ok: true }; console.log(numbers[0]); console.log(mixed.text);",
    );
    assert!(
        ir.contains("call ptr @navascript_array_new(i64 1, i32 0)"),
        "{ir}"
    );
    assert!(
        ir.contains("[3 x i8] c\"\\00\\00\\01\""),
        "expected pointer mask only for the string field: {ir}"
    );
}

#[test]
fn closure_flag_mask_traces_capture_slots_but_not_code() {
    let ir = generate_source(
        "function make(label: string, size: number): () => string { return (): string => { if (size > 0) { return label; } return \"none\"; }; } console.log(make(\"a\", 1)());",
    );
    assert!(ir.contains("c\"__code\\00label\\00size\\00\""), "{ir}");
    assert!(
        ir.contains("[3 x i8] c\"\\00\\01\\01\""),
        "expected closure mask 0 (raw code pointer) and 1 for both capture cells: {ir}"
    );
    assert!(
        ir.contains("define ptr @navascript___navascript_arrow_0(ptr %p0)"),
        "{ir}"
    );
    assert!(
        ir.contains("store ptr %p0, ptr %gcp0"),
        "closure environment parameter must be rooted: {ir}"
    );
}

#[test]
fn scalar_only_functions_do_not_push_root_frames() {
    let ir = generate_source(
        "function add(a: number, b: number): number { return a + b; } console.log(add(1, 2));",
    );
    for chunk in ir.split("define ").skip(1) {
        assert!(
            !chunk.contains("navascript_gc_push_frame"),
            "scalar function must not register GC roots: {chunk}"
        );
    }
}

#[test]
fn every_return_pops_the_root_frame() {
    let ir = generate_source(
        "function choose(flag: boolean, a: string, b: string): string { if (flag) { collect(); return a; } return b; } function make(prefix: string): () => string { return (): string => { if (prefix.length > 0) { return prefix; } return \"none\"; }; } console.log(choose(true, \"x\", \"y\")); console.log(make(\"p\")());",
    );
    let mut rooted_functions = 0;
    for chunk in ir.split("define ").skip(1) {
        if !chunk.contains("navascript_gc_push_frame") {
            continue;
        }
        rooted_functions += 1;
        let lines: Vec<&str> = chunk.lines().map(str::trim).collect();
        let returns: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.starts_with("ret "))
            .map(|(index, _)| index)
            .collect();
        assert!(!returns.is_empty(), "{chunk}");
        let pops = lines
            .iter()
            .filter(|line| **line == "call void @navascript_gc_pop_frame()")
            .count();
        assert_eq!(pops, returns.len(), "mismatched root pops: {chunk}");
        for index in returns {
            assert!(
                index > 0 && lines[index - 1] == "call void @navascript_gc_pop_frame()",
                "return without preceding root pop: {chunk}"
            );
        }
    }
    assert!(rooted_functions >= 3, "expected rooted functions: {ir}");
}

#[test]
fn emits_stack_guard_in_every_function_prologue() {
    let ir = generate_source("function f(n: number): number { return n; }");
    assert!(ir.contains("@navascript_current_sp()"), "{ir}");
    assert!(ir.contains("@navascript_stack_floor()"), "{ir}");
    assert!(ir.contains("icmp uge i64"), "{ir}");
    assert!(ir.contains(".overflow:"), "{ir}");
    assert!(
        ir.contains("call void @navascript_stack_overflow()"),
        "{ir}"
    );
    assert!(
        ir.contains("declare void @navascript_stack_overflow() noreturn"),
        "{ir}"
    );
}

#[test]
fn emits_value_printer_for_aggregate_console_log() {
    let ir = generate_source(
        "let xs: number[] = [1, 2]; console.log(xs); let p = { x: 1 }; console.log(p);",
    );
    assert!(
        ir.contains("call void @navascript_console_log_value(ptr"),
        "{ir}"
    );
    // Static layout descriptors: `an` for number[], `o1:n` for {x: number}.
    assert!(ir.contains("c\"an\\00\""), "{ir}");
    assert!(ir.contains("c\"o1:n\\00\""), "{ir}");
    assert!(
        ir.contains("declare void @navascript_console_log_value(ptr, ptr)"),
        "{ir}"
    );
    // Aggregates must never fall back to the C-string overload.
    assert!(
        !ir.contains("@navascript_console_log_str(ptr %v"),
        "aggregate logged through the string overload: {ir}"
    );
}

#[test]
fn emits_exponent_float_literals_with_a_decimal_point() {
    // The backend rejects exponent-only literals such as `1e-7` as doubles.
    let ir = generate_source("console.log(1e-7);");
    assert!(ir.contains("1.0e-7"), "{ir}");
    assert!(!ir.contains("double 1e-7"), "{ir}");
}

#[test]
fn rejects_out_of_range_literal_indices() {
    let source = "let xs: number[] = [1]; console.log(xs[1000000000000000000000000000000]);";
    let parsed = parse(source);
    assert!(!parsed.diagnostics.has_errors());
    let typed = check(&parsed.program, source);
    assert!(
        !typed.diagnostics.has_errors(),
        "{}",
        typed.diagnostics.render(source)
    );
    let lowered = lower(&parsed.program, &typed.typed, source);
    assert!(
        !lowered.diagnostics.has_errors(),
        "{}",
        lowered.diagnostics.render(source)
    );
    let error = generate(&lowered.module, TRIPLE).expect_err("huge index must not saturate");
    assert!(error.message.contains("integer"), "{error}");
}
