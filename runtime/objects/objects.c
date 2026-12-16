/* Objects: named fields stored in 8-byte slots whose order comes from the
 * compiler's inferred type. Field-name bytes and the per-field pointer mask
 * are static compiler tables; slots live inline in one typed GC block.
 */
#include "navascript_runtime.h"

#include <stdint.h>

NavaScriptObject *navascript_object_new(int64_t count, const char *names,
                                        const uint8_t *pointer_flags) {
    if (count < 0
        || (uint64_t)count > (uint64_t)((SIZE_MAX - NAVASCRIPT_OBJECT_SLOTS_OFFSET) / 8u)) {
        navascript_runtime_error("object field count too large");
    }
    if (count > 0 && (names == NULL || pointer_flags == NULL)) {
        navascript_runtime_error("object_new: missing field metadata");
    }
    size_t bytes = NAVASCRIPT_OBJECT_SLOTS_OFFSET + (size_t)count * 8u;
    NavaScriptObject *object = (NavaScriptObject *)navascript_gc_alloc(
        bytes, NAVASCRIPT_GC_OBJECT, pointer_flags);
    object->count = count;
    object->names = names;
    return object;
}

static unsigned char *navascript_object_slots(NavaScriptObject *object) {
    return (unsigned char *)object + NAVASCRIPT_OBJECT_SLOTS_OFFSET;
}

static void check_field(NavaScriptObject *object, int64_t index) {
    if (object == NULL || index < 0 || index >= object->count) {
        navascript_runtime_error("unknown object field");
    }
}

void navascript_object_set_f64(NavaScriptObject *object, int64_t index, double value) {
    check_field(object, index);
    ((double *)navascript_object_slots(object))[index] = value;
}

double navascript_object_get_f64(NavaScriptObject *object, int64_t index) {
    check_field(object, index);
    return ((double *)navascript_object_slots(object))[index];
}

void navascript_object_set_i64(NavaScriptObject *object, int64_t index, int64_t value) {
    check_field(object, index);
    ((int64_t *)navascript_object_slots(object))[index] = value;
}

int64_t navascript_object_get_i64(NavaScriptObject *object, int64_t index) {
    check_field(object, index);
    return ((int64_t *)navascript_object_slots(object))[index];
}

void navascript_object_set_bool(NavaScriptObject *object, int64_t index, int value) {
    check_field(object, index);
    ((unsigned char *)navascript_object_slots(object))[index * 8] =
        (unsigned char)(value != 0);
}

int navascript_object_get_bool(NavaScriptObject *object, int64_t index) {
    check_field(object, index);
    return ((unsigned char *)navascript_object_slots(object))[index * 8] != 0;
}

void navascript_object_set_ptr(NavaScriptObject *object, int64_t index, void *value) {
    check_field(object, index);
    ((void **)navascript_object_slots(object))[index] = value;
}

void *navascript_object_get_ptr(NavaScriptObject *object, int64_t index) {
    check_field(object, index);
    return ((void **)navascript_object_slots(object))[index];
}
