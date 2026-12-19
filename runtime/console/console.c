/* console.log overloads called from generated code. */
#include "navascript_runtime.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void navascript_console_log_f64(double value) {
    char buffer[64];
    navascript_format_number(value, buffer, sizeof(buffer));
    printf("%s\n", buffer);
}

void navascript_console_log_i64(int64_t value) {
    printf("%lld\n", (long long)value);
}

void navascript_console_log_bool(int value) {
    printf("%s\n", value ? "true" : "false");
}

void navascript_console_log_str(const char *value) {
    printf("%s\n", value ? value : "null");
}


/* Output sink shared by console printing (stdout) and JSON serialization
 * (growable malloc buffer, copied into a GC string at the end). */
typedef struct {
    FILE *file; /* non-NULL: stream output */
    char *buffer;
    size_t length;
    size_t capacity;
    int failed;
    int json;
} PrintSink;

static void sink_write(PrintSink *sink, const char *text, size_t length) {
    if (sink->file != NULL) {
        fwrite(text, 1, length, sink->file);
        return;
    }
    if (sink->failed) {
        return;
    }
    if (sink->length + length + 1 > sink->capacity) {
        size_t capacity = sink->capacity == 0 ? 128 : sink->capacity;
        while (capacity < sink->length + length + 1) {
            capacity *= 2;
        }
        char *grown = (char *)realloc(sink->buffer, capacity);
        if (grown == NULL) {
            sink->failed = 1;
            return;
        }
        sink->buffer = grown;
        sink->capacity = capacity;
    }
    memcpy(sink->buffer + sink->length, text, length);
    sink->length += length;
    sink->buffer[sink->length] = '\0';
}

static void sink_puts(PrintSink *sink, const char *text) {
    sink_write(sink, text, strlen(text));
}

static void sink_putc(PrintSink *sink, char text) {
    sink_write(sink, &text, 1);
}

static void sink_write_json_string(PrintSink *sink, const char *text) {
    if (text == NULL) {
        sink_puts(sink, "null");
        return;
    }
    sink_putc(sink, '"');
    for (const unsigned char *cursor = (const unsigned char *)text; *cursor != '\0'; ++cursor) {
        unsigned char c = *cursor;
        switch (c) {
        case '"': sink_puts(sink, "\\\""); break;
        case '\\': sink_puts(sink, "\\\\"); break;
        case '\n': sink_puts(sink, "\\n"); break;
        case '\r': sink_puts(sink, "\\r"); break;
        case '\t': sink_puts(sink, "\\t"); break;
        case '\b': sink_puts(sink, "\\b"); break;
        case '\f': sink_puts(sink, "\\f"); break;
        default:
            if (c < 0x20) {
                char escape[8];
                snprintf(escape, sizeof(escape), "\\u%04x", c);
                sink_puts(sink, escape);
            } else {
                sink_putc(sink, (char)c);
            }
            break;
        }
    }
    sink_putc(sink, '"');
}

/* ---------------------- aggregate value printing ---------------------- */
/*
 * `console.log` on arrays, objects, function values and tagged `any` values
 * goes through one descriptor-driven printer. The descriptor is a static
 * string emitted by codegen (see `type_descriptor` in the codegen crate):
 *
 *   n number   g bigint   b boolean   s string   f function   ? dynamic
 *   a<element> array
 *   o<count>:<field><field>... object
 *
 * Object field types are listed in slot order; the field names themselves are
 * read from the object header. Untyped slots never reach the printer, so it
 * cannot reinterpret a payload as the wrong kind.
 */

#define NAVASCRIPT_PRINT_DEPTH 32
#define NAVASCRIPT_PRINT_ANCESTORS 32

typedef struct {
    const void *items[NAVASCRIPT_PRINT_ANCESTORS];
    int count;
} PrintAncestors;

static const char *skip_descriptor(const char *descriptor) {
    if (*descriptor == 'a') {
        return skip_descriptor(descriptor + 1);
    }
    if (*descriptor == 'o') {
        const char *cursor = descriptor + 1;
        long count = 0;
        while (*cursor >= '0' && *cursor <= '9') {
            count = count * 10 + (*cursor - '0');
            ++cursor;
        }
        if (*cursor == ':') {
            ++cursor;
        }
        for (long index = 0; index < count; ++index) {
            cursor = skip_descriptor(cursor);
        }
        return cursor;
    }
    return descriptor + 1;
}

static void print_number(PrintSink *sink, double value) {
    char buffer[64];
    navascript_format_number(value, buffer, sizeof(buffer));
    if (sink->json
        && (strcmp(buffer, "NaN") == 0 || strstr(buffer, "Infinity") != NULL)) {
        sink_puts(sink, "null");
        return;
    }
    sink_puts(sink, buffer);
}

static int is_ancestor(const PrintAncestors *ancestors, const void *value) {
    for (int index = 0; index < ancestors->count; ++index) {
        if (ancestors->items[index] == value) {
            return 1;
        }
    }
    return 0;
}

static void push_ancestor(PrintAncestors *ancestors, const void *value) {
    if (ancestors->count < NAVASCRIPT_PRINT_ANCESTORS) {
        ancestors->items[ancestors->count++] = value;
    }
}

static void pop_ancestor(PrintAncestors *ancestors) {
    if (ancestors->count > 0) {
        --ancestors->count;
    }
}

static const unsigned char *array_slot(const NavaScriptArray *array, int64_t index) {
    return (const unsigned char *)array + NAVASCRIPT_ARRAY_SLOTS_OFFSET
        + (size_t)index * 8u;
}

static const unsigned char *object_slot(const NavaScriptObject *object, int64_t index) {
    return (const unsigned char *)object + NAVASCRIPT_OBJECT_SLOTS_OFFSET
        + (size_t)index * 8u;
}

static void print_slot(PrintSink *sink, const unsigned char *slot,
                       const char *descriptor, PrintAncestors *ancestors, int depth);

static void print_array(PrintSink *sink, const NavaScriptArray *array,
                        const char *element, PrintAncestors *ancestors, int depth) {
    if (array == NULL) {
        sink_puts(sink, "null");
        return;
    }
    if (is_ancestor(ancestors, array)) {
        if (sink->json) {
            navascript_runtime_error("JSON.stringify: circular structure");
        }
        sink_puts(sink, "[Circular]");
        return;
    }
    push_ancestor(ancestors, array);
    sink_putc(sink, '[');
    for (int64_t index = 0; index < array->length; ++index) {
        if (index > 0) {
            sink_puts(sink, sink->json ? "," : ", ");
        }
        print_slot(sink, array_slot(array, index), element, ancestors, depth + 1);
    }
    sink_putc(sink, ']');
    pop_ancestor(ancestors);
}

static void print_object(PrintSink *sink, const NavaScriptObject *object,
                         const char *field, PrintAncestors *ancestors, int depth) {
    if (object == NULL) {
        sink_puts(sink, "null");
        return;
    }
    if (is_ancestor(ancestors, object)) {
        if (sink->json) {
            navascript_runtime_error("JSON.stringify: circular structure");
        }
        sink_puts(sink, "[Circular]");
        return;
    }
    const char *cursor = field;
    long described = 0;
    while (*cursor >= '0' && *cursor <= '9') {
        described = described * 10 + (*cursor - '0');
        ++cursor;
    }
    if (*cursor == ':') {
        ++cursor;
    }
    push_ancestor(ancestors, object);
    sink_putc(sink, '{');
    const char *name = object->names;
    for (int64_t index = 0; index < object->count; ++index) {
        if (index > 0) {
            sink_puts(sink, sink->json ? "," : ", ");
        }
        if (sink->json) {
            sink_write_json_string(sink, name != NULL ? name : "?");
            sink_puts(sink, ":");
        } else {
            sink_puts(sink, name != NULL ? name : "?");
            sink_puts(sink, ": ");
        }
        if (index < described) {
            print_slot(sink, object_slot(object, index), cursor, ancestors, depth + 1);
            cursor = skip_descriptor(cursor);
        } else {
            sink_puts(sink, sink->json ? "null" : "?");
        }
        if (name != NULL) {
            name += strlen(name) + 1;
        }
    }
    sink_putc(sink, '}');
    pop_ancestor(ancestors);
}

static void print_box(PrintSink *sink, const NavaScriptValue *boxed,
                      PrintAncestors *ancestors, int depth) {
    if (boxed == NULL) {
        sink_puts(sink, "null");
        return;
    }
    switch (boxed->tag) {
    case 0:
        print_number(sink, boxed->payload.number);
        break;
    case 1:
        { char tmp[32]; snprintf(tmp, sizeof(tmp), "%lld", (long long)boxed->payload.bigint); sink_puts(sink, tmp); }
        break;
    case 2:
        sink_puts(sink, boxed->payload.boolean ? "true" : "false");
        break;
    case 3: {
        const char *text = (const char *)boxed->payload.ref;
        if (sink->json) {
            sink_write_json_string(sink, text);
        } else {
            sink_puts(sink, text != NULL ? text : "null");
        }
        break;
    }
    case 4:
        sink_puts(sink, sink->json ? "null" : "[object]");
        break;
    case 7: {
        /* Parsed array: elements are boxes. */
        NavaScriptArray *array = (NavaScriptArray *)boxed->payload.ref;
        if (array == NULL) {
            sink_puts(sink, "null");
            break;
        }
        if (is_ancestor(ancestors, array)) {
            if (sink->json) {
                navascript_runtime_error("JSON.stringify: circular structure");
            }
            sink_puts(sink, "[Circular]");
            break;
        }
        push_ancestor(ancestors, array);
        sink_putc(sink, '[');
        for (int64_t i = 0; i < array->length; ++i) {
            if (i > 0) {
                sink_puts(sink, sink->json ? "," : ", ");
            }
            print_box(sink, (NavaScriptValue *)navascript_array_get_ptr(array, i),
                      ancestors, depth + 1);
        }
        sink_putc(sink, ']');
        pop_ancestor(ancestors);
        break;
    }
    case 8: {
        /* Parsed object: fields are boxes, names from the header table. */
        NavaScriptObject *object = (NavaScriptObject *)boxed->payload.ref;
        if (object == NULL) {
            sink_puts(sink, "null");
            break;
        }
        if (is_ancestor(ancestors, object)) {
            if (sink->json) {
                navascript_runtime_error("JSON.stringify: circular structure");
            }
            sink_puts(sink, "[Circular]");
            break;
        }
        push_ancestor(ancestors, object);
        sink_putc(sink, '{');
        const char *name = object->names;
        for (int64_t i = 0; i < object->count; ++i) {
            if (i > 0) {
                sink_puts(sink, sink->json ? "," : ", ");
            }
            if (sink->json) {
                sink_write_json_string(sink, name != NULL ? name : "?");
                sink_puts(sink, ":");
            } else {
                sink_puts(sink, name != NULL ? name : "?");
                sink_puts(sink, ": ");
            }
            print_box(sink, (NavaScriptValue *)navascript_object_get_ptr(object, i),
                      ancestors, depth + 1);
            if (name != NULL) {
                name += strlen(name) + 1;
            }
        }
        sink_putc(sink, '}');
        pop_ancestor(ancestors);
        break;
    }
    case 5:
        sink_puts(sink, "null");
        break;
    case 6:
        sink_puts(sink, sink->json ? "null" : "undefined");
        break;
    default:
        sink_puts(sink, "[unknown]");
        break;
    }
    (void)ancestors;
    (void)depth;
}

/* Print one typed 8-byte slot (or tagged box) according to `descriptor`. */
static void print_slot(PrintSink *sink, const unsigned char *slot,
                       const char *descriptor, PrintAncestors *ancestors, int depth) {
    if (depth > NAVASCRIPT_PRINT_DEPTH) {
        if (sink->json) {
            navascript_runtime_error("JSON.stringify: nesting too deep");
        }
        sink_puts(sink, "[...]");
        return;
    }
    switch (*descriptor) {
    case 'n': {
        double value;
        memcpy(&value, slot, sizeof(value));
        print_number(sink, value);
        break;
    }
    case 'g': {
        int64_t value;
        memcpy(&value, slot, sizeof(value));
        { char tmp[32]; snprintf(tmp, sizeof(tmp), "%lld", (long long)value); sink_puts(sink, tmp); }
        break;
    }
    case 'b':
        sink_puts(sink, slot[0] != 0 ? "true" : "false");
        break;
    case 's': {
        const char *text;
        memcpy(&text, slot, sizeof(text));
        if (sink->json) {
            sink_write_json_string(sink, text);
        } else {
            sink_puts(sink, text != NULL ? text : "null");
        }
        break;
    }
    case 'f':
        sink_puts(sink, sink->json ? "null" : "[Function]");
        break;
    case 'u':
        sink_puts(sink, sink->json ? "null" : "undefined");
        break;
    case '?': {
        NavaScriptValue *boxed;
        memcpy(&boxed, slot, sizeof(boxed));
        print_box(sink, boxed, ancestors, depth);
        break;
    }
    case 'a': {
        NavaScriptArray *array;
        memcpy(&array, slot, sizeof(array));
        print_array(sink, array, descriptor + 1, ancestors, depth);
        break;
    }
    case 'o': {
        NavaScriptObject *object;
        memcpy(&object, slot, sizeof(object));
        print_object(sink, object, descriptor + 1, ancestors, depth);
        break;
    }
    default:
        sink_puts(sink, "[unknown]");
        break;
    }
}

static void print_typed_value(PrintSink *sink, void *value, const char *descriptor) {
    PrintAncestors ancestors = {{0}, 0};
    if (descriptor == NULL) {
        sink_puts(sink, sink->json ? "null" : "[unknown]");
        return;
    }
    switch (*descriptor) {
    case 'n': {
        double number;
        memcpy(&number, &value, sizeof(number));
        print_number(sink, number);
        break;
    }
    case 'g': {
        int64_t bigint;
        memcpy(&bigint, &value, sizeof(bigint));
        char tmp[32];
        snprintf(tmp, sizeof(tmp), "%lld", (long long)bigint);
        sink_puts(sink, tmp);
        break;
    }
    case 'b':
        sink_puts(sink, value != NULL ? "true" : "false");
        break;
    case 'a':
        print_array(sink, (NavaScriptArray *)value, descriptor + 1, &ancestors, 0);
        break;
    case 'o':
        print_object(sink, (NavaScriptObject *)value, descriptor + 1, &ancestors, 0);
        break;
    case '?':
        print_box(sink, (NavaScriptValue *)value, &ancestors, 0);
        break;
    case 'f':
        sink_puts(sink, sink->json ? "null" : "[Function]");
        break;
    case 'u':
        sink_puts(sink, sink->json ? "null" : "undefined");
        break;
    case 's': {
        const char *text = (const char *)value;
        if (sink->json) {
            sink_write_json_string(sink, text);
        } else {
            sink_puts(sink, text != NULL ? text : "null");
        }
        break;
    }
    default:
        sink_puts(sink, sink->json ? "null" : "[unknown]");
        break;
    }
}

void navascript_console_log_value(void *value, const char *descriptor) {
    PrintSink sink = {stdout, NULL, 0, 0, 0, 0};
    print_typed_value(&sink, value, descriptor);
    sink_putc(&sink, '\n');
}

/* JSON.stringify: compact JSON text for a typed value. Function and
 * undefined values become `null` (JavaScript returns `undefined` for a
 * top-level undefined/function — a deliberate divergence), circular
 * structures and over-deep nesting are fatal runtime errors. */
char *navascript_json_stringify(void *value, const char *descriptor) {
    PrintSink sink = {NULL, NULL, 0, 0, 0, 1};
    print_typed_value(&sink, value, descriptor);
    if (sink.failed) {
        free(sink.buffer);
        navascript_runtime_error("JSON.stringify: out of memory");
    }
    char *result = (char *)navascript_alloc(sink.length + 1);
    if (sink.length > 0) {
        memcpy(result, sink.buffer, sink.length);
    }
    result[sink.length] = '\0';
    free(sink.buffer);
    return result;
}

/* console.error mirrors console.log to stderr. */
void navascript_console_error_f64(double value) {
    char buffer[64];
    navascript_format_number(value, buffer, sizeof(buffer));
    fprintf(stderr, "%s\n", buffer);
}

void navascript_console_error_i64(int64_t value) {
    fprintf(stderr, "%lld\n", (long long)value);
}

void navascript_console_error_bool(int value) {
    fprintf(stderr, "%s\n", value ? "true" : "false");
}

void navascript_console_error_str(const char *value) {
    fprintf(stderr, "%s\n", value ? value : "null");
}

void navascript_console_error_value(void *value, const char *descriptor) {
    PrintSink sink = {stderr, NULL, 0, 0, 0, 0};
    print_typed_value(&sink, value, descriptor);
    sink_putc(&sink, '\n');
}
