/* Arrays: fixed-length sequences of 8-byte slots with typed accessors.
 * The header and slots are one typed GC block, so tracing sees a single
 * object and cannot observe a half-initialized array.
 */
#include "navascript_runtime.h"

#include <stdint.h>
#include <stdio.h>

NavaScriptArray *navascript_array_new(int64_t length, int32_t pointer_slots) {
    if (length < 0) {
        navascript_runtime_error("negative array length");
    }
    if ((uint64_t)length
        > (uint64_t)((SIZE_MAX - NAVASCRIPT_ARRAY_SLOTS_OFFSET) / 8u)) {
        navascript_runtime_error("array length too large");
    }
    size_t bytes = NAVASCRIPT_ARRAY_SLOTS_OFFSET + (size_t)length * 8u;
    NavaScriptArray *array =
        (NavaScriptArray *)navascript_gc_alloc(bytes, NAVASCRIPT_GC_ARRAY, NULL);
    array->length = length;
    array->pointer_slots = pointer_slots ? 1 : 0;
    array->reserved = 0;
    return array;
}

static unsigned char *navascript_array_slots(NavaScriptArray *array) {
    return (unsigned char *)array + NAVASCRIPT_ARRAY_SLOTS_OFFSET;
}

static void check_index(NavaScriptArray *array, int64_t index) {
    if (array == NULL || index < 0 || index >= array->length) {
        navascript_runtime_error("array index out of bounds");
    }
}

void navascript_array_set_f64(NavaScriptArray *array, int64_t index, double value) {
    check_index(array, index);
    ((double *)navascript_array_slots(array))[index] = value;
}

double navascript_array_get_f64(NavaScriptArray *array, int64_t index) {
    check_index(array, index);
    return ((double *)navascript_array_slots(array))[index];
}

void navascript_array_set_i64(NavaScriptArray *array, int64_t index, int64_t value) {
    check_index(array, index);
    ((int64_t *)navascript_array_slots(array))[index] = value;
}

int64_t navascript_array_get_i64(NavaScriptArray *array, int64_t index) {
    check_index(array, index);
    return ((int64_t *)navascript_array_slots(array))[index];
}

void navascript_array_set_bool(NavaScriptArray *array, int64_t index, int value) {
    check_index(array, index);
    ((unsigned char *)navascript_array_slots(array))[index * 8] =
        (unsigned char)(value != 0);
}

int navascript_array_get_bool(NavaScriptArray *array, int64_t index) {
    check_index(array, index);
    return ((unsigned char *)navascript_array_slots(array))[index * 8] != 0;
}

void navascript_array_set_ptr(NavaScriptArray *array, int64_t index, void *value) {
    check_index(array, index);
    ((void **)navascript_array_slots(array))[index] = value;
}

void *navascript_array_get_ptr(NavaScriptArray *array, int64_t index) {
    check_index(array, index);
    return ((void **)navascript_array_slots(array))[index];
}

int64_t navascript_array_length(NavaScriptArray *array) {
    return array == NULL ? 0 : array->length;
}
