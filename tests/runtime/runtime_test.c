/* Unit tests for the C runtime. Compiled and run by tests/runtime/runtime.rs. */
#include "navascript_runtime.h"

#include <assert.h>
#include <float.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

int navascript_runtime_test_main(void) {
    navascript_gc_init();

    /* Stack guard: disabled (floor 0) until main initialises it; afterwards
     * the floor sits below the current stack pointer by the usable limit. */
    assert(navascript_stack_floor() == 0);
    navascript_stack_limit_init();
    assert(navascript_stack_floor() > 0);
    assert(navascript_current_sp() >= navascript_stack_floor());
    assert(navascript_stack_floor() < navascript_current_sp());

    void *a = navascript_alloc(1);
    void *b = navascript_alloc(7);
    void *empty = navascript_alloc(0);
    assert(((uintptr_t)a % 16) == 0);
    assert(((uintptr_t)b % 16) == 0);
    assert(((uintptr_t)empty % 16) == 0);
    assert(empty != NULL);
    assert((uintptr_t)b >= (uintptr_t)a + 8);

    char *hello = navascript_string_concat("hello ", "world");
    void *hello_roots[1];
    hello_roots[0] = &hello;
    navascript_gc_push_frame(hello_roots, 1);
    assert(strcmp(hello, "hello world") == 0);
    assert(navascript_string_length(hello) == 11);
    assert(navascript_string_equals(hello, "hello world"));
    assert(!navascript_string_equals(hello, "hello"));
    char *first = navascript_string_char_at(hello, 0);
    assert(strcmp(first, "h") == 0);
    char *as_text = navascript_number_to_string(42.0);
    assert(strcmp(as_text, "42") == 0);
    assert(strcmp(navascript_number_to_string(NAN), "NaN") == 0);
    assert(strcmp(navascript_number_to_string(INFINITY), "Infinity") == 0);
    assert(strcmp(navascript_number_to_string(-INFINITY), "-Infinity") == 0);

    /* JavaScript Number#toString layout: shortest round-trip decimal, with
     * positional form in [1e-6, 1e21) and scientific form (no leading zero
     * in the exponent) outside it. */
    assert(strcmp(navascript_number_to_string(0.1 + 0.2), "0.30000000000000004") == 0);
    assert(strcmp(navascript_number_to_string(1.0 / 3.0), "0.3333333333333333") == 0);
    assert(strcmp(navascript_number_to_string(1e-7), "1e-7") == 0);
    assert(strcmp(navascript_number_to_string(1.5e-7), "1.5e-7") == 0);
    assert(strcmp(navascript_number_to_string(0.000001234), "0.000001234") == 0);
    assert(strcmp(navascript_number_to_string(1e20), "100000000000000000000") == 0);
    assert(strcmp(navascript_number_to_string(1e21), "1e+21") == 0);
    assert(strcmp(navascript_number_to_string(123456789012345680000.0),
                  "123456789012345680000") == 0);
    assert(strcmp(navascript_number_to_string(DBL_MAX),
                  "1.7976931348623157e+308") == 0);
    assert(strcmp(navascript_number_to_string(5e-324), "5e-324") == 0);
    assert(strcmp(navascript_number_to_string(-0.0), "0") == 0);
    assert(strcmp(navascript_number_to_string(-1.5), "-1.5") == 0);

    /* Truthiness: only null, the empty string, zero and false are falsy. */
    assert(navascript_string_truthy(NULL) == 0);
    assert(navascript_string_truthy("") == 0);
    assert(navascript_string_truthy("x") == 1);

    /* Fractional code points name no character and must not truncate. */
    assert(navascript_char_class(65.5) == 0.0);

    /* Stdlib string methods. */
    assert(strcmp(navascript_str_to_upper("aBc9"), "ABC9") == 0);
    assert(strcmp(navascript_str_to_lower("AbC9"), "abc9") == 0);
    assert(strcmp(navascript_str_trim_both("  x  "), "x") == 0);
    assert(strcmp(navascript_str_trim_start("  x  "), "x  ") == 0);
    assert(strcmp(navascript_str_trim_end("  x  "), "  x") == 0);
    assert(navascript_str_includes("hello", "ell", 0.0));
    assert(!navascript_str_includes("hello", "ell", 2.0));
    assert(navascript_str_starts_with("hello", "he", 0.0));
    assert(navascript_str_ends_with("hello", "lo", INFINITY));
    assert(navascript_str_index_of_from("hello o", "o", 5.0) == 6.0);
    assert(strcmp(navascript_str_substring("hello", 3.0, 1.0), "el") == 0);
    assert(strcmp(navascript_str_repeat("ab", 3.0), "ababab") == 0);
    assert(strcmp(navascript_str_pad_start("5", 3.0, "0"), "005") == 0);
    assert(strcmp(navascript_str_pad_end("5", 4.0, "xy"), "5xyx") == 0);
    assert(strcmp(navascript_str_replace("hello", "l", "L"), "heLlo") == 0);
    assert(strcmp(navascript_str_replace_all("hello", "l", "L"), "heLLo") == 0);
    assert(strcmp(navascript_str_char_at("hello", 1.0), "e") == 0);
    assert(strcmp(navascript_str_char_at("hello", 99.0), "") == 0);
    {
        NavaScriptArray *parts = navascript_str_split("a,b,,c", ",");
        assert(navascript_array_length(parts) == 4);
        assert(strcmp((const char *)navascript_array_get_ptr(parts, 2), "") == 0);
    }
    assert(navascript_parse_int("42px") == 42.0);
    assert(navascript_parse_int("0x1F") == 31.0);
    assert(isnan(navascript_parse_int("nope")));
    assert(navascript_parse_float("2.5x") == 2.5);
    assert(navascript_is_nan(NAN));
    assert(!navascript_is_finite(INFINITY));
    assert(navascript_date_now() > 0.0);
    {
        double roll = navascript_math_random();
        assert(roll >= 0.0 && roll < 1.0);
        NavaScriptArray *codes = navascript_array_new(2, 0);
        navascript_array_set_f64(codes, 0, 72.0); /* 'H' */
        navascript_array_set_f64(codes, 1, 105.0); /* 'i' */
        assert(strcmp(navascript_str_from_codes(codes, 0), "Hi") == 0);
        assert(navascript_gc_is_array(codes) == 1);
        assert(navascript_gc_is_array(NULL) == 0);
        assert(navascript_gc_is_array((void *)"literal") == 0);
    }

    /* Unicode flags: 1 whitespace, 2 alphabetic, 4 numeric. */
    assert(navascript_char_class(' ') == 1.0);
    assert(navascript_char_class('\t') == 1.0);
    assert(navascript_char_class('A') == 2.0);
    assert(navascript_char_class('7') == 4.0);
    assert(navascript_char_class(0x00E9) == 2.0); /* é */
    assert(navascript_char_class(0x0661) == 4.0); /* Arabic-Indic digit one */
    assert(navascript_char_class(0x3000) == 1.0); /* ideographic space */
    assert(navascript_char_class(0x1F600) == 0.0); /* emoji */
    assert(navascript_char_class(-1.0) == 0.0);
    assert(navascript_char_class(0x110000) == 0.0);

    /* Adjacent freed blocks are coalesced during sweep: a later allocation
     * larger than any individual block reuses the start of the combined run
     * and is fully zero-filled. A live guard pins the start of the run so the
     * reused address is deterministic. */
    char *guard = navascript_string_concat("coalesce ", "guard");
    void *guard_roots[1];
    guard_roots[0] = &guard;
    navascript_gc_push_frame(guard_roots, 1);
    navascript_collect();
    void *left = navascript_alloc(200u * 1024u);
    void *middle = navascript_alloc(200u * 1024u);
    void *right = navascript_alloc(200u * 1024u);
    assert((uintptr_t)left < (uintptr_t)middle);
    assert((uintptr_t)middle < (uintptr_t)right);
    navascript_collect();
    void *merged = navascript_alloc(500u * 1024u);
    assert(merged == left);
    assert(((unsigned char *)merged)[0] == 0);
    assert(((unsigned char *)merged)[500u * 1024u - 1] == 0);
    assert(strcmp(guard, "coalesce guard") == 0);
    navascript_gc_pop_frame();

    /* Large allocations grow the heap without moving earlier data; the root
     * frame keeps hello alive even if an automatic collection runs. */
    void *large = navascript_alloc(2u * 1024u * 1024u);
    assert(((uintptr_t)large % 8) == 0);
    assert(strcmp(hello, "hello world") == 0);

    NavaScriptArray *numbers = navascript_array_new(2, 0);
    navascript_array_set_f64(numbers, 0, 3.5);
    navascript_array_set_f64(numbers, 1, 8.0);
    assert(navascript_array_get_f64(numbers, 0) == 3.5);
    assert(navascript_array_length(numbers) == 2);

    /* Stdlib array methods over the unrooted fixture arrays (asserted
     * immediately, before any later collection can reclaim them). */
    assert(strcmp(navascript_array_join_f64(numbers, "-"), "3.5-8") == 0);
    assert(navascript_array_includes_f64(numbers, 8.0));
    assert(navascript_array_index_of_f64(numbers, 3.5) == 0.0);
    assert(navascript_array_index_of_f64(numbers, 9.0) == -1.0);
    {
        NavaScriptArray *sliced = navascript_array_slice(numbers, -1.0, INFINITY);
        assert(navascript_array_length(sliced) == 1);
        assert(navascript_array_get_f64(sliced, 0) == 8.0);
        NavaScriptArray *joined = navascript_array_concat(numbers, sliced);
        assert(navascript_array_length(joined) == 3);
        NavaScriptArray *reversed = navascript_array_reverse(numbers);
        assert(navascript_array_get_f64(reversed, 0) == 8.0);
    }

    NavaScriptArray *flags = navascript_array_new(2, 0);
    navascript_array_set_bool(flags, 1, 1);
    assert(navascript_array_get_bool(flags, 0) == 0);
    assert(navascript_array_get_bool(flags, 1) == 1);
    assert(navascript_array_get_f64(numbers, 1) == 8.0); /* bool slots don't corrupt neighbours */

    static const uint8_t object_flags[3] = {0, 1, 0};
    NavaScriptObject *object = navascript_object_new(3, "n\0name\0ok\0", object_flags);
    navascript_object_set_f64(object, 0, 2.0);
    navascript_object_set_ptr(object, 1, hello);
    navascript_object_set_bool(object, 2, 1);
    assert(navascript_object_get_f64(object, 0) == 2.0);
    assert(strcmp((const char *)navascript_object_get_ptr(object, 1), "hello world") == 0);
    assert(navascript_object_get_bool(object, 2) == 1);

    NavaScriptArray *bigints = navascript_array_new(1, 0);
    navascript_array_set_i64(bigints, 0, 123);
    assert(navascript_array_get_i64(bigints, 0) == 123);
    {
        NavaScriptArray *pushed = navascript_array_push_i64(bigints, -5);
        assert(navascript_array_length(pushed) == 2);
        assert(navascript_array_length(bigints) == 1);
        assert(navascript_array_get_i64(pushed, 1) == -5);
    }
    static const uint8_t bigint_flags[1] = {0};
    NavaScriptObject *boxed = navascript_object_new(1, "v\0", bigint_flags);
    navascript_object_set_i64(boxed, 0, -7);
    assert(navascript_object_get_i64(boxed, 0) == -7);
    assert(navascript_bigint_div(9, 2) == 4);
    assert(navascript_bigint_mod(9, 2) == 1);
    assert(navascript_bigint_pow(2, 10) == 1024);
    assert(navascript_bigint_pow(-3, 3) == -27);

    /* Precise tracing follows typed children only and ignores non-pointer
     * fields even when they contain pointer-like values. Root cells are
     * registered before building the graph so an automatic collection during
     * construction is safe. */
    char *nested = NULL;
    NavaScriptArray *strings = NULL;
    NavaScriptObject *holder = NULL;
    NavaScriptValue *box = NULL;
    void *graph_roots[4];
    graph_roots[0] = &nested;
    graph_roots[1] = &strings;
    graph_roots[2] = &holder;
    graph_roots[3] = &box;
    navascript_gc_push_frame(graph_roots, 4);
    nested = navascript_string_concat("nested ", "value");
    strings = navascript_array_new(1, 1);
    navascript_array_set_ptr(strings, 0, nested);
    static const uint8_t holder_flags[2] = {0, 1};
    holder = navascript_object_new(2, "code\0text\0", holder_flags);
    navascript_object_set_ptr(holder, 0, (void *)(uintptr_t)1);
    navascript_object_set_ptr(holder, 1, nested);
    box = navascript_box_string(nested);
    for (int index = 0; index < 100; ++index) {
        (void)navascript_alloc(64);
    }
    (void)navascript_string_concat("unrooted", " garbage");
    navascript_collect();
    assert(strcmp((const char *)navascript_array_get_ptr(strings, 0), "nested value") == 0);
    assert(strcmp((const char *)navascript_object_get_ptr(holder, 1), "nested value") == 0);
    assert(strcmp(navascript_as_string(box), "nested value") == 0);
    /* Tagged truthiness follows the payload: zero, empty and null are
     * falsy; every reference is truthy. Boxes are asserted immediately
     * after creation so no allocation can collect them first. */
    assert(navascript_truthy(navascript_box_number(0.0)) == 0);
    assert(navascript_truthy(navascript_box_number(1.0)) == 1);
    assert(navascript_truthy(navascript_box_bigint(0)) == 0);
    assert(navascript_truthy(navascript_box_bool(0)) == 0);
    assert(navascript_truthy(navascript_box_bool(1)) == 1);
    assert(navascript_truthy(navascript_box_string("")) == 0);
    assert(navascript_truthy(navascript_box_string("x")) == 1);
    assert(navascript_truthy(navascript_box_null()) == 0);
    assert(navascript_truthy(NULL) == 0);
    double graph_bytes = navascript_live_bytes();
    assert(graph_bytes > 0.0);
    navascript_gc_pop_frame();
    navascript_collect();
    assert(navascript_live_bytes() < graph_bytes);
    assert(strcmp(hello, "hello world") == 0);

    /* Each tracing edge keeps its own child alive on its own. */
    navascript_collect();
    double isolated_baseline = navascript_live_bytes();
    {
        NavaScriptArray *arr = navascript_array_new(1, 1);
        void *roots[1];
        roots[0] = &arr;
        navascript_gc_push_frame(roots, 1);
        navascript_array_set_ptr(arr, 0, navascript_string_concat("array ", "child"));
        navascript_collect();
        assert(strcmp((const char *)navascript_array_get_ptr(arr, 0), "array child") == 0);
        navascript_gc_pop_frame();
        navascript_collect();
        assert(navascript_live_bytes() == isolated_baseline);
    }
    {
        static const uint8_t only_text_flags[2] = {0, 1};
        NavaScriptObject *obj = navascript_object_new(2, "n\0text\0", only_text_flags);
        void *roots[1];
        roots[0] = &obj;
        navascript_gc_push_frame(roots, 1);
        navascript_object_set_f64(obj, 0, 7.0);
        navascript_object_set_ptr(obj, 1, navascript_string_concat("object ", "child"));
        navascript_collect();
        assert(navascript_object_get_f64(obj, 0) == 7.0);
        assert(strcmp((const char *)navascript_object_get_ptr(obj, 1), "object child") == 0);
        navascript_gc_pop_frame();
        navascript_collect();
        assert(navascript_live_bytes() == isolated_baseline);
    }
    {
        char *child = navascript_string_concat("box ", "child");
        NavaScriptValue *string_box = NULL;
        void *roots[2];
        roots[0] = &child;
        roots[1] = &string_box;
        navascript_gc_push_frame(roots, 2);
        string_box = navascript_box_string(child);
        navascript_collect();
        assert(strcmp(navascript_as_string(string_box), "box child") == 0);
        navascript_gc_pop_frame();
        navascript_collect();
        assert(navascript_live_bytes() == isolated_baseline);
    }
    {
        static const uint8_t chain_flags[1] = {1};
        NavaScriptObject *outer = navascript_object_new(1, "items\0", chain_flags);
        NavaScriptArray *items = NULL;
        NavaScriptValue *boxed_child = NULL;
        char *chain_text = NULL;
        void *roots[4];
        roots[0] = &outer;
        roots[1] = &items;
        roots[2] = &boxed_child;
        roots[3] = &chain_text;
        navascript_gc_push_frame(roots, 4);
        items = navascript_array_new(1, 1);
        chain_text = navascript_string_concat("nested ", "chain");
        boxed_child = navascript_box_string(chain_text);
        navascript_array_set_ptr(items, 0, boxed_child);
        navascript_object_set_ptr(outer, 0, items);
        navascript_collect();
        NavaScriptArray *live_items =
            (NavaScriptArray *)navascript_object_get_ptr(outer, 0);
        NavaScriptValue *live_box =
            (NavaScriptValue *)navascript_array_get_ptr(live_items, 0);
        assert(strcmp(navascript_as_string(live_box), "nested chain") == 0);
        navascript_gc_pop_frame();
        navascript_collect();
        assert(navascript_live_bytes() == isolated_baseline);
    }
    {
        /* Non-heap pointer-shaped values in traced slots are ignored by the
         * pointer map and never dereferenced during marking. */
        const char *literal = "static literal";
        NavaScriptArray *arr = navascript_array_new(2, 1);
        navascript_array_set_ptr(arr, 0, (void *)literal);
        navascript_array_set_ptr(arr, 1, (void *)(uintptr_t)0x1234);
        void *roots[1];
        roots[0] = &arr;
        navascript_gc_push_frame(roots, 1);
        navascript_collect();
        assert(navascript_array_get_ptr(arr, 0) == (void *)literal);
        assert(navascript_array_get_ptr(arr, 1) == (void *)(uintptr_t)0x1234);
        navascript_gc_pop_frame();
        navascript_collect();
        assert(navascript_live_bytes() == isolated_baseline);
    }

    /* A global root cell survives without an active stack frame. */
    void *global_value = navascript_string_concat("global ", "root");
    navascript_gc_add_global_root(&global_value);
    navascript_collect();
    assert(strcmp((const char *)global_value, "global root") == 0);

    /* Signed index conversion and substring bounds. */
    assert(navascript_number_index(-5.0) == -5);
    assert(navascript_number_index(-9223372036854775808.0) == INT64_MIN);
    assert(navascript_number_index(9223372036854774784.0) == INT64_MAX - 1023);
    char *sliced = navascript_str_slice(hello, -5.0, 100.0);
    assert(strcmp(sliced, "world") == 0);
    assert(strcmp(navascript_str_slice(hello, 100.0, 200.0), "") == 0);
    assert(strcmp(navascript_str_slice(hello, -100.0, 2.0), "he") == 0);
    assert(strcmp(navascript_str_slice(hello, 5.0, 2.0), "") == 0);
    assert(navascript_str_char_code_at(hello, -1.0) == -1.0);
    assert(navascript_str_char_code_at(hello, 0.0) == (double)'h');
    assert(navascript_str_char_code_at(hello, 11.0) == -1.0);
    assert(navascript_str_char_code_at(hello, 12.0) == -1.0);

    /* Cycles are traced through typed slots and reclaimed once unrooted. */
    navascript_collect();
    double before_cycle = navascript_live_bytes();
    NavaScriptArray *cycle_a = navascript_array_new(1, 1);
    NavaScriptArray *cycle_b = navascript_array_new(1, 1);
    navascript_array_set_ptr(cycle_a, 0, cycle_b);
    navascript_array_set_ptr(cycle_b, 0, cycle_a);
    void *cycle_roots[1];
    cycle_roots[0] = &cycle_a;
    navascript_gc_push_frame(cycle_roots, 1);
    navascript_collect();
    NavaScriptArray *cycle_next = (NavaScriptArray *)navascript_array_get_ptr(cycle_a, 0);
    assert(cycle_next == cycle_b);
    assert(navascript_array_get_ptr(cycle_next, 0) == (void *)cycle_a);
    double with_cycle = navascript_live_bytes();
    assert(with_cycle > before_cycle);
    navascript_gc_pop_frame();
    navascript_collect();
    assert(navascript_live_bytes() == before_cycle);

    /* Nested frames keep only their own live roots across collection. */
    char *outer = navascript_string_concat("outer ", "frame");
    void *outer_roots[1];
    outer_roots[0] = &outer;
    navascript_gc_push_frame(outer_roots, 1);
    char *inner = navascript_string_concat("inner ", "frame");
    void *inner_roots[1];
    inner_roots[0] = &inner;
    navascript_gc_push_frame(inner_roots, 1);
    navascript_collect();
    assert(strcmp(outer, "outer frame") == 0);
    assert(strcmp(inner, "inner frame") == 0);
    double both_frames = navascript_live_bytes();
    navascript_gc_pop_frame();
    navascript_collect();
    assert(strcmp(outer, "outer frame") == 0);
    assert(navascript_live_bytes() < both_frames);
    navascript_gc_pop_frame();
    navascript_collect();
    assert(navascript_live_bytes() == before_cycle);

    /* Allocation crossing the automatic threshold preserves rooted values
     * and recycles transient blocks instead of growing without bound. */
    char *auto_live = navascript_string_concat("auto ", "live");
    void *auto_roots[1];
    auto_roots[0] = &auto_live;
    navascript_gc_push_frame(auto_roots, 1);
    for (int index = 0; index < 300; ++index) {
        void *garbage = navascript_alloc(64u * 1024u);
        assert(garbage != NULL);
    }
    assert(strcmp(auto_live, "auto live") == 0);
    double during_auto = navascript_live_bytes();
    assert(during_auto > 0.0);
    assert(during_auto < 12u * 1024u * 1024u);
    navascript_gc_pop_frame();
    navascript_collect();
    assert(navascript_live_bytes() == before_cycle);

    /* Repeated collection is idempotent. */
    double stable = navascript_live_bytes();
    navascript_collect();
    navascript_collect();
    assert(navascript_live_bytes() == stable);

    /* A freed block is recycled from the free list instead of growing the
     * heap and keeps its stable address. */
    navascript_collect();
    double reuse_baseline = navascript_live_bytes();
    char *candidate = navascript_string_concat("reuse ", "me");
    void *candidate_address = (void *)candidate;
    assert(strcmp(candidate, "reuse me") == 0);
    navascript_collect();
    assert(navascript_live_bytes() == reuse_baseline);
    char *reused = navascript_string_concat("reuse ", "me");
    assert((void *)reused == candidate_address);
    assert(strcmp(reused, "reuse me") == 0);
    navascript_collect();
    assert(navascript_live_bytes() == reuse_baseline);

    puts("runtime unit tests passed");
    return 0;
}

#ifndef NAVASCRIPT_SKIP_TEST_MAIN
int main(void) {
    return navascript_runtime_test_main();
}
#endif
