/* Standard-library builtins needed by a compiler written in NavaScript:
 * file I/O, process arguments, string helpers and array growth.
 * All buffers are GC-managed raw blocks (ADR-0036); callers must keep their
 * pointer arguments rooted while a runtime call can allocate.
 */
#include "navascript_runtime.h"

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int navascript_argc = 0;
static char **navascript_argv = NULL;
static NavaScriptArray *navascript_process_args = NULL;
static int navascript_process_args_rooted = 0;

void navascript_init_io(int argc, char **argv) {
    navascript_argc = argc;
    navascript_argv = argv;
}

char *navascript_read_file(const char *path) {
    if (path == NULL) {
        navascript_runtime_error("read_file: null path");
    }
    FILE *file = fopen(path, "rb");
    if (file == NULL) {
        navascript_runtime_error("read_file: cannot open file");
    }
    if (fseek(file, 0, SEEK_END) != 0) {
        fclose(file);
        navascript_runtime_error("read_file: cannot seek");
    }
    long length = ftell(file);
    if (length < 0) {
        fclose(file);
        navascript_runtime_error("read_file: cannot determine size");
    }
    rewind(file);
    size_t size = (size_t)length;
    if (size == SIZE_MAX) {
        fclose(file);
        navascript_runtime_error("read_file: file too large");
    }
    char *buffer = (char *)navascript_alloc(size + 1);
    size_t read = fread(buffer, 1, size, file);
    int failed = ferror(file);
    fclose(file);
    if (failed) {
        navascript_runtime_error("read_file: read failed");
    }
    if (read != size) {
        navascript_runtime_error("read_file: short read");
    }
    buffer[read] = '\0';
    return buffer;
}

void navascript_write_file(const char *path, const char *contents) {
    if (path == NULL || contents == NULL) {
        navascript_runtime_error("write_file: null argument");
    }
    FILE *file = fopen(path, "wb");
    if (file == NULL) {
        navascript_runtime_error("write_file: cannot open file");
    }
    size_t length = strlen(contents);
    if (fwrite(contents, 1, length, file) != length) {
        fclose(file);
        navascript_runtime_error("write_file: write failed");
    }
    if (fclose(file) != 0) {
        navascript_runtime_error("write_file: close failed");
    }
}

NavaScriptArray *navascript_get_argv(void) {
    if (!navascript_process_args_rooted) {
        navascript_gc_add_global_root(&navascript_process_args);
        navascript_process_args_rooted = 1;
    }
    if (navascript_process_args == NULL) {
        int count = 0;
        if (navascript_argv != NULL && navascript_argc > 1) {
            count = navascript_argc - 1;
        }
        NavaScriptArray *args = navascript_array_new(count, 1);
        navascript_process_args = args;
        for (int index = 0; index < count; ++index) {
            navascript_array_set_ptr(
                navascript_process_args, index, navascript_argv[index + 1]);
        }
    }
    return navascript_process_args;
}

char *navascript_str_slice(const char *value, double start_value, double end_value) {
    if (value == NULL) {
        navascript_runtime_error("str_slice: null string");
    }
    size_t size = strlen(value);
    if (size > (size_t)INT64_MAX) {
        navascript_runtime_error("str_slice: string too large");
    }
    int64_t length = (int64_t)size;
    int64_t start = navascript_number_index(start_value);
    int64_t end = navascript_number_index(end_value);
    if (start < 0) {
        start += length;
    }
    if (start < 0) {
        start = 0;
    } else if (start > length) {
        start = length;
    }
    if (end < 0) {
        end += length;
    }
    if (end < 0) {
        end = 0;
    } else if (end > length) {
        end = length;
    }
    if (end < start) {
        end = start;
    }
    size_t count = (size_t)(end - start);
    char *result = (char *)navascript_alloc(count + 1);
    if (count > 0) {
        memcpy(result, value + start, count);
    }
    result[count] = '\0';
    return result;
}

double navascript_str_index_of(const char *value, const char *needle) {
    if (value == NULL || needle == NULL) {
        navascript_runtime_error("str_index_of: null argument");
    }
    const char *found = strstr(value, needle);
    return (double)(found == NULL ? -1 : (int64_t)(found - value));
}

double navascript_str_char_code_at(const char *value, double index_value) {
    if (value == NULL) {
        navascript_runtime_error("str_char_code_at: null string");
    }
    int64_t index = navascript_number_index(index_value);
    size_t length = strlen(value);
    if (index < 0 || (uint64_t)index >= (uint64_t)length) {
        return -1.0;
    }
    return (double)(unsigned char)value[index];
}

static NavaScriptArray *push_copy(NavaScriptArray *array, int64_t count) {
    NavaScriptArray *result = navascript_array_new(count + 1, 0);
    for (int64_t index = 0; index < count; ++index) {
        double number = navascript_array_get_f64(array, index);
        navascript_array_set_f64(result, index, number);
    }
    return result;
}

double navascript_str_compare(const char *left, const char *right) {
    if (left == NULL || right == NULL) {
        navascript_runtime_error("str_compare: null argument");
    }
    int compared = strcmp(left, right);
    return compared < 0 ? -1.0 : (compared > 0 ? 1.0 : 0.0);
}

int64_t navascript_number_index(double value) {
    /* Check against ±2^63 explicitly: casting a double equal to 2^63 to
     * int64_t is undefined behaviour even though (double)INT64_MAX rounds up
     * to that value. */
    if (!isfinite(value) || value != trunc(value)
        || value < -9223372036854775808.0 || value >= 9223372036854775808.0) {
        navascript_runtime_error("index must be a finite integer");
    }
    return (int64_t)value;
}

NavaScriptArray *navascript_array_push_number(NavaScriptArray *array, double value) {
    if (array == NULL) {
        navascript_runtime_error("array_push_number: null array");
    }
    int64_t count = navascript_array_length(array);
    if (count < 0 || count == INT64_MAX) {
        navascript_runtime_error("array too large");
    }
    NavaScriptArray *result = push_copy(array, count);
    navascript_array_set_f64(result, count, value);
    return result;
}

NavaScriptArray *navascript_array_push_string(NavaScriptArray *array, const char *value) {
    if (array == NULL || value == NULL) {
        navascript_runtime_error("array_push_string: null argument");
    }
    int64_t count = navascript_array_length(array);
    if (count < 0 || count == INT64_MAX) {
        navascript_runtime_error("array too large");
    }
    NavaScriptArray *result = navascript_array_new(count + 1, 1);
    for (int64_t index = 0; index < count; ++index) {
        navascript_array_set_ptr(result, index, navascript_array_get_ptr(array, index));
    }
    navascript_array_set_ptr(result, count, (void *)value);
    return result;
}

/* Tagged values for `any` and mixed unions (Phase 8.1). The tag is checked on
 * every unbox, so a wrong cast is a runtime error rather than a reinterpreted
 * pointer. */
static NavaScriptValue *navascript_box_alloc(void) {
    return (NavaScriptValue *)navascript_gc_alloc(
        sizeof(NavaScriptValue), NAVASCRIPT_GC_BOX, NULL);
}

NavaScriptValue *navascript_box_number(double value) {
    NavaScriptValue *boxed = navascript_box_alloc();
    boxed->tag = 0;
    boxed->payload.number = value;
    return boxed;
}

NavaScriptValue *navascript_box_bigint(int64_t value) {
    NavaScriptValue *boxed = navascript_box_alloc();
    boxed->tag = 1;
    boxed->payload.bigint = value;
    return boxed;
}

NavaScriptValue *navascript_box_bool(int32_t value) {
    NavaScriptValue *boxed = navascript_box_alloc();
    boxed->tag = 2;
    boxed->payload.boolean = value;
    return boxed;
}

NavaScriptValue *navascript_box_string(const char *value) {
    NavaScriptValue *boxed = navascript_box_alloc();
    boxed->tag = 3;
    boxed->payload.ref = (void *)value;
    return boxed;
}

NavaScriptValue *navascript_box_ref(void *value) {
    NavaScriptValue *boxed = navascript_box_alloc();
    boxed->tag = 4;
    boxed->payload.ref = value;
    return boxed;
}

NavaScriptValue *navascript_box_undefined(void) {
    NavaScriptValue *boxed = navascript_box_alloc();
    boxed->tag = 6;
    boxed->payload.ref = NULL;
    return boxed;
}

NavaScriptValue *navascript_box_null(void) {
    NavaScriptValue *boxed = navascript_box_alloc();
    boxed->tag = 5;
    boxed->payload.ref = NULL;
    return boxed;
}

static NavaScriptValue *expect_tag(NavaScriptValue *value, int64_t tag, const char *name) {
    if (value == NULL || value->tag != tag) {
        navascript_runtime_error(name);
    }
    return value;
}

double navascript_as_number(NavaScriptValue *value) {
    return expect_tag(value, 0, "as_number: value is not a number")->payload.number;
}

int64_t navascript_as_bigint(NavaScriptValue *value) {
    return expect_tag(value, 1, "as_bigint: value is not a bigint")->payload.bigint;
}

int32_t navascript_as_bool(NavaScriptValue *value) {
    return expect_tag(value, 2, "as_bool: value is not a boolean")->payload.boolean;
}

const char *navascript_as_string(NavaScriptValue *value) {
    return (const char *)expect_tag(value, 3, "as_string: value is not a string")->payload.ref;
}

/* Strict equality for tagged values: same tag and equal payload (strings by
 * content, references by identity, NaN unequal to itself). `null` (5) and
 * `undefined` (6) are distinct tags, so `null === undefined` is false here —
 * loose `==` between them is lowered to an IsNull test instead. */
int navascript_dynamic_equals(NavaScriptValue *left, NavaScriptValue *right) {
    if (left == NULL || right == NULL) {
        return left == right;
    }
    if (left->tag != right->tag) {
        return 0;
    }
    switch (left->tag) {
    case 0:
        return left->payload.number == right->payload.number;
    case 1:
        return left->payload.bigint == right->payload.bigint;
    case 2:
        return left->payload.boolean == right->payload.boolean;
    case 3: {
        const char *a = (const char *)left->payload.ref;
        const char *b = (const char *)right->payload.ref;
        if (a == NULL || b == NULL) {
            return a == b;
        }
        return strcmp(a, b) == 0;
    }
    case 4:
        return left->payload.ref == right->payload.ref;
    default:
        return 1; /* null and undefined each equal themselves */
    }
}

double navascript_tag_of(NavaScriptValue *value) {
    if (value == NULL) {
        navascript_runtime_error("tag_of: null value");
    }
    return (double)value->tag;
}

/* JavaScript truthiness for tagged values: zero, the empty string and null
 * are falsy; every reference is truthy. */
int navascript_truthy(NavaScriptValue *value) {
    if (value == NULL) {
        return 0;
    }
    switch (value->tag) {
    case 0:
        return value->payload.number != 0.0 && !isnan(value->payload.number);
    case 1:
        return value->payload.bigint != 0;
    case 2:
        return value->payload.boolean != 0;
    case 3: {
        const char *text = (const char *)value->payload.ref;
        return text != NULL && text[0] != '\0';
    }
    case 5:
    case 6: /* null and undefined are both falsy */
        return 0;
    default:
        return 1;
    }
}
