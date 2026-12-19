//! Runtime source bundle and LLVM declarations.

use std::fmt::Write;

use navascript_ir::{IrType, Value};

/// (flattened output name, repository-relative path, source text).
pub const RUNTIME_FILES: &[(&str, &str, &str)] = &[
    (
        "navascript_runtime.h",
        "navascript_runtime.h",
        include_str!("../../../runtime/navascript_runtime.h"),
    ),
    (
        "memory.c",
        "memory/memory.c",
        include_str!("../../../runtime/memory/memory.c"),
    ),
    (
        "strings.c",
        "strings/strings.c",
        include_str!("../../../runtime/strings/strings.c"),
    ),
    (
        "arrays.c",
        "arrays/arrays.c",
        include_str!("../../../runtime/arrays/arrays.c"),
    ),
    (
        "objects.c",
        "objects/objects.c",
        include_str!("../../../runtime/objects/objects.c"),
    ),
    (
        "bigint.c",
        "bigint/bigint.c",
        include_str!("../../../runtime/bigint/bigint.c"),
    ),
    ("io.c", "io/io.c", include_str!("../../../runtime/io/io.c")),
    (
        "stack.c",
        "stack/stack.c",
        include_str!("../../../runtime/stack/stack.c"),
    ),
    (
        "math.c",
        "math/math.c",
        include_str!("../../../runtime/math/math.c"),
    ),
    (
        "unicode.c",
        "unicode/unicode.c",
        include_str!("../../../runtime/unicode/unicode.c"),
    ),
    (
        "console.c",
        "console/console.c",
        include_str!("../../../runtime/console/console.c"),
    ),
    (
        "navascript_runtime.c",
        "navascript_runtime.c",
        include_str!("../../../runtime/navascript_runtime.c"),
    ),
];

pub(super) const RUNTIME_DECLS: &[&str] = &[
    "declare double @llvm.pow.f64(double, double) nounwind readnone",
    "declare double @llvm.fabs.f64(double) nounwind readnone",
    "declare double @llvm.floor.f64(double) nounwind readnone",
    "declare double @llvm.ceil.f64(double) nounwind readnone",
    "declare double @llvm.sqrt.f64(double) nounwind readnone",
    "declare double @navascript_math_max(double, double) nounwind",
    "declare double @navascript_math_min(double, double) nounwind",
    "declare double @navascript_math_round(double) nounwind",
    "declare void @navascript_console_log_f64(double) nounwind",
    "declare void @navascript_console_log_bool(i32) nounwind",
    "declare void @navascript_console_log_str(ptr) nounwind",
    "declare void @navascript_console_log_i64(i64) nounwind",
    "declare void @navascript_console_log_value(ptr, ptr) nounwind",
    "declare i32 @navascript_truthy(ptr) nounwind",
    "declare i64 @navascript_bigint_div(i64, i64) nounwind",
    "declare i64 @navascript_bigint_mod(i64, i64) nounwind",
    "declare i64 @navascript_bigint_pow(i64, i64) nounwind",
    "declare void @navascript_runtime_error(ptr) nounwind",
    "declare i64 @navascript_current_sp() nounwind",
    "declare i64 @navascript_stack_floor() nounwind",
    "declare void @navascript_stack_overflow() noreturn",
    "declare ptr @navascript_string_concat(ptr, ptr) nounwind",
    "declare ptr @navascript_number_to_string(double) nounwind",
    "declare i32 @navascript_string_truthy(ptr) nounwind",
    "declare i32 @navascript_string_equals(ptr, ptr) nounwind",
    "declare i64 @navascript_string_length(ptr) nounwind",
    "declare ptr @navascript_string_char_at(ptr, i64) nounwind",
    "declare ptr @navascript_array_new(i64, i32) nounwind",
    "declare void @navascript_array_set_f64(ptr, i64, double) nounwind",
    "declare double @navascript_array_get_f64(ptr, i64) nounwind",
    "declare void @navascript_array_set_i64(ptr, i64, i64) nounwind",
    "declare i64 @navascript_array_get_i64(ptr, i64) nounwind",
    "declare void @navascript_array_set_bool(ptr, i64, i32) nounwind",
    "declare i32 @navascript_array_get_bool(ptr, i64) nounwind",
    "declare void @navascript_array_set_ptr(ptr, i64, ptr) nounwind",
    "declare ptr @navascript_array_get_ptr(ptr, i64) nounwind",
    "declare i64 @navascript_array_length(ptr) nounwind",
    "declare ptr @navascript_object_new(i64, ptr, ptr) nounwind",
    "declare void @navascript_object_set_f64(ptr, i64, double) nounwind",
    "declare double @navascript_object_get_f64(ptr, i64) nounwind",
    "declare void @navascript_object_set_i64(ptr, i64, i64) nounwind",
    "declare i64 @navascript_object_get_i64(ptr, i64) nounwind",
    "declare void @navascript_object_set_bool(ptr, i64, i32) nounwind",
    "declare i32 @navascript_object_get_bool(ptr, i64) nounwind",
    "declare void @navascript_object_set_ptr(ptr, i64, ptr) nounwind",
    "declare ptr @navascript_object_get_ptr(ptr, i64) nounwind",
    // Internal helpers declared for ABI completeness (ADR-0016 audit).
    "declare void @navascript_gc_init()",
    "declare void @navascript_gc_push_frame(ptr, i64) nounwind",
    "declare void @navascript_gc_pop_frame() nounwind",
    "declare void @navascript_collect()",
    "declare double @navascript_live_bytes()",
    "declare ptr @navascript_alloc(i64) nounwind",
    "declare void @navascript_format_number(double, ptr, i64) nounwind",
    // Phase 9 stdlib: file I/O, process arguments and collection helpers.
    "declare ptr @navascript_read_file(ptr) nounwind",
    "declare void @navascript_write_file(ptr, ptr) nounwind",
    "declare ptr @navascript_get_argv() nounwind",
    "declare ptr @navascript_str_slice(ptr, double, double) nounwind",
    "declare double @navascript_str_index_of(ptr, ptr) nounwind",
    "declare double @navascript_str_compare(ptr, ptr) nounwind",
    "declare double @navascript_str_char_code_at(ptr, double) nounwind",
    "declare double @navascript_char_class(double) nounwind",
    "declare i64 @navascript_number_index(double)",
    // Tagged dynamic values (`any` and mixed unions).
    "declare ptr @navascript_box_number(double)",
    "declare ptr @navascript_box_bigint(i64)",
    "declare ptr @navascript_box_bool(i32)",
    "declare ptr @navascript_box_string(ptr)",
    "declare ptr @navascript_box_ref(ptr)",
    "declare ptr @navascript_box_undefined()",
    "declare ptr @navascript_box_null()",
    "declare double @navascript_as_number(ptr)",
    "declare i64 @navascript_as_bigint(ptr)",
    "declare i32 @navascript_as_bool(ptr)",
    "declare ptr @navascript_as_string(ptr)",
    "declare double @navascript_tag_of(ptr)",
    "declare i32 @navascript_dynamic_equals(ptr, ptr)",
    "declare ptr @navascript_typeof_tag(double) nounwind",
    "declare ptr @navascript_array_push_number(ptr, double) nounwind",
    "declare ptr @navascript_array_push_string(ptr, ptr) nounwind",
    // Stdlib string/array methods and conversions.
    "declare ptr @navascript_str_to_upper(ptr) nounwind",
    "declare ptr @navascript_str_to_lower(ptr) nounwind",
    "declare ptr @navascript_str_trim_both(ptr) nounwind",
    "declare ptr @navascript_str_trim_start(ptr) nounwind",
    "declare ptr @navascript_str_trim_end(ptr) nounwind",
    "declare double @navascript_str_index_of_from(ptr, ptr, double) nounwind",
    "declare i32 @navascript_str_includes(ptr, ptr, double) nounwind",
    "declare i32 @navascript_str_starts_with(ptr, ptr, double) nounwind",
    "declare i32 @navascript_str_ends_with(ptr, ptr, double) nounwind",
    "declare ptr @navascript_str_substring(ptr, double, double) nounwind",
    "declare ptr @navascript_str_repeat(ptr, double) nounwind",
    "declare ptr @navascript_str_pad_start(ptr, double, ptr) nounwind",
    "declare ptr @navascript_str_pad_end(ptr, double, ptr) nounwind",
    "declare ptr @navascript_str_replace(ptr, ptr, ptr) nounwind",
    "declare ptr @navascript_str_replace_all(ptr, ptr, ptr) nounwind",
    "declare ptr @navascript_str_char_at(ptr, double) nounwind",
    "declare ptr @navascript_str_split(ptr, ptr) nounwind",
    "declare double @navascript_parse_int(ptr) nounwind",
    "declare double @navascript_parse_float(ptr) nounwind",
    "declare i32 @navascript_is_nan(double) nounwind",
    "declare i32 @navascript_is_finite(double) nounwind",
    "declare ptr @navascript_array_join_f64(ptr, ptr) nounwind",
    "declare ptr @navascript_array_join_i64(ptr, ptr) nounwind",
    "declare ptr @navascript_array_join_bool(ptr, ptr) nounwind",
    "declare ptr @navascript_array_join_ptr(ptr, ptr) nounwind",
    "declare ptr @navascript_array_slice(ptr, double, double) nounwind",
    "declare ptr @navascript_array_concat(ptr, ptr) nounwind",
    "declare ptr @navascript_array_reverse(ptr) nounwind",
    "declare ptr @navascript_array_push_i64(ptr, i64) nounwind",
    "declare ptr @navascript_array_push_bool(ptr, i32) nounwind",
    "declare i32 @navascript_array_includes_f64(ptr, double) nounwind",
    "declare double @navascript_array_index_of_f64(ptr, double) nounwind",
    "declare i32 @navascript_array_includes_i64(ptr, i64) nounwind",
    "declare double @navascript_array_index_of_i64(ptr, i64) nounwind",
    "declare i32 @navascript_array_includes_bool(ptr, i32) nounwind",
    "declare double @navascript_array_index_of_bool(ptr, i32) nounwind",
    "declare i32 @navascript_array_includes_ptr(ptr, ptr) nounwind",
    "declare double @navascript_array_index_of_ptr(ptr, ptr) nounwind",
    "declare i32 @navascript_array_includes_str(ptr, ptr) nounwind",
    "declare double @navascript_array_index_of_str(ptr, ptr) nounwind",
    "declare ptr @navascript_json_parse(ptr) nounwind",
    "declare ptr @navascript_json_stringify(ptr, ptr) nounwind",
    "declare ptr @navascript_dynamic_to_string(ptr) nounwind",
    "declare double @navascript_dynamic_to_number(ptr) nounwind",
    "declare void @navascript_exit(double) nounwind",
    "declare void @navascript_assert(i32, ptr) nounwind",
    "declare void @navascript_sleep(double) nounwind",
    "declare ptr @navascript_get_env(ptr) nounwind",
    "declare double @navascript_date_now() nounwind",
    "declare ptr @navascript_str_from_codes(ptr, i64) nounwind",
    "declare double @navascript_math_random() nounwind",
    "declare ptr @navascript_array_range(double) nounwind",
    "declare i32 @navascript_gc_is_array(ptr) nounwind",
    "declare ptr @navascript_bigint_to_string(i64) nounwind",
    "declare ptr @navascript_bool_to_string(i32) nounwind",
    "declare double @navascript_bool_to_number(i32) nounwind",
    "declare double @navascript_bigint_to_number(i64) nounwind",
    "declare double @navascript_number_from_string(ptr) nounwind",
    "declare void @navascript_console_error_f64(double) nounwind",
    "declare void @navascript_console_error_i64(i64) nounwind",
    "declare void @navascript_console_error_bool(i32) nounwind",
    "declare void @navascript_console_error_str(ptr) nounwind",
    "declare void @navascript_console_error_value(ptr, ptr) nounwind",
];

pub(super) fn escape_llvm_string(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'\\' => out.push_str("\\5C"),
            b'"' => out.push_str("\\22"),
            b'\n' => out.push_str("\\0A"),
            b'\t' => out.push_str("\\09"),
            b'\r' => out.push_str("\\0D"),
            0x20..=0x7E => out.push(byte as char),
            other => {
                let _ = write!(out, "\\{other:02X}");
            }
        }
    }
    out
}

/// Generate textual LLVM IR for a verified NavaScript module.
pub(super) fn llvm_string_bytes(encoded: &str) -> usize {
    let chars: Vec<char> = encoded.chars().collect();
    let mut index = 0;
    let mut bytes = 0;
    while index < chars.len() {
        if chars[index] == '\\' && index + 2 < chars.len() {
            index += 3;
        } else {
            index += 1;
        }
        bytes += 1;
    }
    bytes
}

pub(super) fn encode_field_names(fields: &[(String, IrType)]) -> String {
    let mut encoded = String::new();
    for (name, _) in fields {
        encoded.push_str(&escape_llvm_string(name));
        encoded.push_str("\\00");
    }
    encoded
}

pub(super) fn encode_pointer_flags(fields: &[(String, IrType)]) -> String {
    let mut encoded = String::new();
    for (_, ty) in fields {
        encoded.push_str(if super::types::is_gc_pointer(ty) {
            "\\01"
        } else {
            "\\00"
        });
    }
    encoded
}

/// Closure slot 0 is a raw code address, not a heap reference, so it is
/// excluded from tracing even though its declared type is a function.
pub(super) fn encode_closure_flags(captures: &[(String, IrType, Value)]) -> String {
    let mut encoded = String::from("\\00");
    for (_, ty, _) in captures {
        encoded.push_str(if super::types::is_gc_pointer(ty) {
            "\\01"
        } else {
            "\\00"
        });
    }
    encoded
}
