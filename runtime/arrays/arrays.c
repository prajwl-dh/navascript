/* Arrays: fixed-length sequences of 8-byte slots with typed accessors.
 * The header and slots are one typed GC block, so tracing sees a single
 * object and cannot observe a half-initialized array.
 */
#include "navascript_runtime.h"

#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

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

/* ------------------------- stdlib array methods ------------------------- */
/* Slot layout is shared by every element type (8-byte slots), so slice,
 * concat and reverse copy raw slots; join/includes/indexOf are typed. */

static unsigned char *slots_of(NavaScriptArray *array) {
    return (unsigned char *)array + NAVASCRIPT_ARRAY_SLOTS_OFFSET;
}

static void *copy_slots(NavaScriptArray *source, int64_t count) {
    NavaScriptArray *result = navascript_array_new(count, source->pointer_slots);
    return result;
}

static int64_t slice_bound(double value, int64_t length, int64_t fallback) {
    double truncated;
    if (isnan(value)) {
        return 0;
    }
    if (isinf(value)) {
        return value > 0 ? (fallback > 0 ? length : 0) : 0;
    }
    truncated = trunc(value);
    if (truncated >= 9223372036854775808.0) {
        return length;
    }
    if (truncated < -9223372036854775808.0) {
        return 0;
    }
    int64_t index = (int64_t)truncated;
    if (index < 0) {
        index += length;
    }
    if (index < 0) {
        return 0;
    }
    if (index > length) {
        return length;
    }
    return index;
}

NavaScriptArray *navascript_array_slice(NavaScriptArray *array, double begin, double end) {
    if (array == NULL) {
        navascript_runtime_error("array slice: null array");
    }
    int64_t length = array->length;
    int64_t from = slice_bound(begin, length, 0);
    int64_t to = slice_bound(end, length, 1);
    if (to < from) {
        to = from;
    }
    NavaScriptArray *result = copy_slots(array, to - from);
    if (to > from) {
        memcpy(slots_of(result), slots_of(array) + (size_t)from * 8u,
               (size_t)(to - from) * 8u);
    }
    return result;
}

NavaScriptArray *navascript_array_concat(NavaScriptArray *left, NavaScriptArray *right) {
    if (left == NULL || right == NULL) {
        navascript_runtime_error("array concat: null array");
    }
    if (left->length > INT64_MAX - right->length) {
        navascript_runtime_error("array too large");
    }
    NavaScriptArray *result = navascript_array_new(
        left->length + right->length,
        left->pointer_slots || right->pointer_slots);
    if (left->length > 0) {
        memcpy(slots_of(result), slots_of(left), (size_t)left->length * 8u);
    }
    if (right->length > 0) {
        memcpy(slots_of(result) + (size_t)left->length * 8u, slots_of(right),
               (size_t)right->length * 8u);
    }
    return result;
}

NavaScriptArray *navascript_array_reverse(NavaScriptArray *array) {
    if (array == NULL) {
        navascript_runtime_error("array reverse: null array");
    }
    NavaScriptArray *result = copy_slots(array, array->length);
    for (int64_t i = 0; i < array->length; ++i) {
        memcpy(slots_of(result) + (size_t)i * 8u,
               slots_of(array) + (size_t)(array->length - 1 - i) * 8u, 8u);
    }
    return result;
}

NavaScriptArray *navascript_array_push_i64(NavaScriptArray *array, int64_t value) {
    if (array == NULL) {
        navascript_runtime_error("array push: null array");
    }
    if (array->length == INT64_MAX) {
        navascript_runtime_error("array too large");
    }
    NavaScriptArray *result = navascript_array_new(array->length + 1, 0);
    if (array->length > 0) {
        memcpy(slots_of(result), slots_of(array), (size_t)array->length * 8u);
    }
    ((int64_t *)slots_of(result))[array->length] = value;
    return result;
}

NavaScriptArray *navascript_array_push_bool(NavaScriptArray *array, int value) {
    if (array == NULL) {
        navascript_runtime_error("array push: null array");
    }
    if (array->length == INT64_MAX) {
        navascript_runtime_error("array too large");
    }
    NavaScriptArray *result = navascript_array_new(array->length + 1, 0);
    if (array->length > 0) {
        memcpy(slots_of(result), slots_of(array), (size_t)array->length * 8u);
    }
    ((unsigned char *)slots_of(result))[array->length * 8] = (unsigned char)(value != 0);
    return result;
}

static char *join_impl(NavaScriptArray *array, const char *separator, int kind) {
    if (array == NULL) {
        navascript_runtime_error("array join: null array");
    }
    if (separator == NULL) {
        navascript_runtime_error("array join: null separator");
    }
    size_t separator_length = strlen(separator);
    size_t total = 1;
    for (int64_t i = 0; i < array->length; ++i) {
        char buffer[64];
        const char *piece = buffer;
        if (kind == 0) {
            navascript_format_number(navascript_array_get_f64(array, i), buffer, sizeof(buffer));
        } else if (kind == 1) {
            snprintf(buffer, sizeof(buffer), "%lld",
                     (long long)navascript_array_get_i64(array, i));
            (void)piece;
        } else if (kind == 2) {
            snprintf(buffer, sizeof(buffer), "%s",
                     navascript_array_get_bool(array, i) ? "true" : "false");
        } else {
            const char *text = (const char *)navascript_array_get_ptr(array, i);
            piece = text != NULL ? text : "";
            if (i > 0) {
                total += separator_length;
            }
            total += strlen(piece);
            continue;
        }
        if (i > 0) {
            total += separator_length;
        }
        total += strlen(buffer);
    }
    char *result = (char *)navascript_alloc(total);
    size_t out = 0;
    for (int64_t i = 0; i < array->length; ++i) {
        char buffer[64];
        const char *piece = buffer;
        if (kind == 0) {
            navascript_format_number(navascript_array_get_f64(array, i), buffer, sizeof(buffer));
        } else if (kind == 1) {
            snprintf(buffer, sizeof(buffer), "%lld",
                     (long long)navascript_array_get_i64(array, i));
        } else if (kind == 2) {
            snprintf(buffer, sizeof(buffer), "%s",
                     navascript_array_get_bool(array, i) ? "true" : "false");
        } else {
            const char *text = (const char *)navascript_array_get_ptr(array, i);
            piece = text != NULL ? text : "";
        }
        if (i > 0) {
            memcpy(result + out, separator, separator_length);
            out += separator_length;
        }
        size_t piece_length = strlen(piece);
        memcpy(result + out, piece, piece_length);
        out += piece_length;
    }
    result[out] = '\0';
    return result;
}

char *navascript_array_join_f64(NavaScriptArray *array, const char *separator) {
    return join_impl(array, separator, 0);
}

char *navascript_array_join_i64(NavaScriptArray *array, const char *separator) {
    return join_impl(array, separator, 1);
}

char *navascript_array_join_bool(NavaScriptArray *array, const char *separator) {
    return join_impl(array, separator, 2);
}

char *navascript_array_join_ptr(NavaScriptArray *array, const char *separator) {
    return join_impl(array, separator, 3);
}

int navascript_array_includes_f64(NavaScriptArray *array, double value) {
    if (array == NULL) {
        navascript_runtime_error("array includes: null array");
    }
    for (int64_t i = 0; i < array->length; ++i) {
        double element = navascript_array_get_f64(array, i);
        if (element == value || (isnan(element) && isnan(value))) {
            return 1;
        }
    }
    return 0;
}

double navascript_array_index_of_f64(NavaScriptArray *array, double value) {
    if (array == NULL) {
        navascript_runtime_error("array indexOf: null array");
    }
    for (int64_t i = 0; i < array->length; ++i) {
        if (navascript_array_get_f64(array, i) == value) {
            return (double)i;
        }
    }
    return -1.0;
}

int navascript_array_includes_i64(NavaScriptArray *array, int64_t value) {
    if (array == NULL) {
        navascript_runtime_error("array includes: null array");
    }
    for (int64_t i = 0; i < array->length; ++i) {
        if (navascript_array_get_i64(array, i) == value) {
            return 1;
        }
    }
    return 0;
}

double navascript_array_index_of_i64(NavaScriptArray *array, int64_t value) {
    if (array == NULL) {
        navascript_runtime_error("array indexOf: null array");
    }
    for (int64_t i = 0; i < array->length; ++i) {
        if (navascript_array_get_i64(array, i) == value) {
            return (double)i;
        }
    }
    return -1.0;
}

int navascript_array_includes_bool(NavaScriptArray *array, int value) {
    if (array == NULL) {
        navascript_runtime_error("array includes: null array");
    }
    for (int64_t i = 0; i < array->length; ++i) {
        if (navascript_array_get_bool(array, i) == (value != 0)) {
            return 1;
        }
    }
    return 0;
}

double navascript_array_index_of_bool(NavaScriptArray *array, int value) {
    if (array == NULL) {
        navascript_runtime_error("array indexOf: null array");
    }
    for (int64_t i = 0; i < array->length; ++i) {
        if (navascript_array_get_bool(array, i) == (value != 0)) {
            return (double)i;
        }
    }
    return -1.0;
}

int navascript_array_includes_ptr(NavaScriptArray *array, void *value) {
    if (array == NULL) {
        navascript_runtime_error("array includes: null array");
    }
    for (int64_t i = 0; i < array->length; ++i) {
        if (navascript_array_get_ptr(array, i) == value) {
            return 1;
        }
    }
    return 0;
}

/* Pointer-identity search for object/array/function elements. */
double navascript_array_index_of_ptr(NavaScriptArray *array, void *value) {
    if (array == NULL) {
        navascript_runtime_error("array indexOf: null array");
    }
    for (int64_t i = 0; i < array->length; ++i) {
        if (navascript_array_get_ptr(array, i) == value) {
            return (double)i;
        }
    }
    return -1.0;
}

/* String-content search for string elements (JavaScript strict equality on
 * strings compares contents). */
int navascript_array_includes_str(NavaScriptArray *array, const char *value) {
    if (array == NULL) {
        navascript_runtime_error("array includes: null array");
    }
    if (value == NULL) {
        navascript_runtime_error("array includes: null argument");
    }
    for (int64_t i = 0; i < array->length; ++i) {
        const char *element = (const char *)navascript_array_get_ptr(array, i);
        if (element != NULL && strcmp(element, value) == 0) {
            return 1;
        }
    }
    return 0;
}

double navascript_array_index_of_str(NavaScriptArray *array, const char *value) {
    if (array == NULL) {
        navascript_runtime_error("array indexOf: null array");
    }
    if (value == NULL) {
        navascript_runtime_error("array indexOf: null argument");
    }
    for (int64_t i = 0; i < array->length; ++i) {
        const char *element = (const char *)navascript_array_get_ptr(array, i);
        if (element != NULL && strcmp(element, value) == 0) {
            return (double)i;
        }
    }
    return -1.0;
}

/* Utility global: [0, 1, ..., count-1] as a number array (negative or NaN
 * counts yield the empty array). */
NavaScriptArray *navascript_array_range(double count_value) {
    int64_t count = 0;
    if (!isnan(count_value) && count_value > 0) {
        double truncated = trunc(count_value);
        count = truncated >= 9223372036854775808.0 ? INT64_MAX : (int64_t)truncated;
    }
    NavaScriptArray *result = navascript_array_new(count, 0);
    for (int64_t i = 0; i < count; ++i) {
        navascript_array_set_f64(result, i, (double)i);
    }
    return result;
}
