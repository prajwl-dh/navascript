/* console.log overloads called from generated code. */
#include "navascript_runtime.h"

#include <stdio.h>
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

static void print_number(double value) {
    char buffer[64];
    navascript_format_number(value, buffer, sizeof(buffer));
    fputs(buffer, stdout);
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

static void print_slot(const unsigned char *slot, const char *descriptor,
                       PrintAncestors *ancestors, int depth);

static void print_array(const NavaScriptArray *array, const char *element,
                        PrintAncestors *ancestors, int depth) {
    if (array == NULL) {
        fputs("null", stdout);
        return;
    }
    if (is_ancestor(ancestors, array)) {
        fputs("[Circular]", stdout);
        return;
    }
    push_ancestor(ancestors, array);
    fputc('[', stdout);
    for (int64_t index = 0; index < array->length; ++index) {
        if (index > 0) {
            fputs(", ", stdout);
        }
        print_slot(array_slot(array, index), element, ancestors, depth + 1);
    }
    fputc(']', stdout);
    pop_ancestor(ancestors);
}

static void print_object(const NavaScriptObject *object, const char *field,
                         PrintAncestors *ancestors, int depth) {
    if (object == NULL) {
        fputs("null", stdout);
        return;
    }
    if (is_ancestor(ancestors, object)) {
        fputs("[Circular]", stdout);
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
    fputc('{', stdout);
    const char *name = object->names;
    for (int64_t index = 0; index < object->count; ++index) {
        if (index > 0) {
            fputs(", ", stdout);
        }
        fputs(name != NULL ? name : "?", stdout);
        fputs(": ", stdout);
        if (index < described) {
            print_slot(object_slot(object, index), cursor, ancestors, depth + 1);
            cursor = skip_descriptor(cursor);
        } else {
            fputs("?", stdout);
        }
        if (name != NULL) {
            name += strlen(name) + 1;
        }
    }
    fputc('}', stdout);
    pop_ancestor(ancestors);
}

static void print_box(const NavaScriptValue *boxed, PrintAncestors *ancestors,
                      int depth) {
    if (boxed == NULL) {
        fputs("null", stdout);
        return;
    }
    switch (boxed->tag) {
    case 0:
        print_number(boxed->payload.number);
        break;
    case 1:
        printf("%lld", (long long)boxed->payload.bigint);
        break;
    case 2:
        fputs(boxed->payload.boolean ? "true" : "false", stdout);
        break;
    case 3: {
        const char *text = (const char *)boxed->payload.ref;
        fputs(text != NULL ? text : "null", stdout);
        break;
    }
    case 4:
        fputs("[object]", stdout);
        break;
    case 5:
        fputs("null", stdout);
        break;
    case 6:
        fputs("undefined", stdout);
        break;
    default:
        fputs("[unknown]", stdout);
        break;
    }
    (void)ancestors;
    (void)depth;
}

/* Print one typed 8-byte slot (or tagged box) according to `descriptor`. */
static void print_slot(const unsigned char *slot, const char *descriptor,
                       PrintAncestors *ancestors, int depth) {
    if (depth > NAVASCRIPT_PRINT_DEPTH) {
        fputs("[...]", stdout);
        return;
    }
    switch (*descriptor) {
    case 'n': {
        double value;
        memcpy(&value, slot, sizeof(value));
        print_number(value);
        break;
    }
    case 'g': {
        int64_t value;
        memcpy(&value, slot, sizeof(value));
        printf("%lld", (long long)value);
        break;
    }
    case 'b':
        fputs(slot[0] != 0 ? "true" : "false", stdout);
        break;
    case 's': {
        const char *text;
        memcpy(&text, slot, sizeof(text));
        fputs(text != NULL ? text : "null", stdout);
        break;
    }
    case 'f':
        fputs("[Function]", stdout);
        break;
    case 'u':
        fputs("undefined", stdout);
        break;
    case '?': {
        NavaScriptValue *boxed;
        memcpy(&boxed, slot, sizeof(boxed));
        print_box(boxed, ancestors, depth);
        break;
    }
    case 'a': {
        NavaScriptArray *array;
        memcpy(&array, slot, sizeof(array));
        print_array(array, descriptor + 1, ancestors, depth);
        break;
    }
    case 'o': {
        NavaScriptObject *object;
        memcpy(&object, slot, sizeof(object));
        print_object(object, descriptor + 1, ancestors, depth);
        break;
    }
    default:
        fputs("[unknown]", stdout);
        break;
    }
}

void navascript_console_log_value(void *value, const char *descriptor) {
    PrintAncestors ancestors = {{0}, 0};
    if (descriptor == NULL) {
        fputs("[unknown]", stdout);
    } else {
        switch (*descriptor) {
        case 'a':
            print_array((NavaScriptArray *)value, descriptor + 1, &ancestors, 0);
            break;
        case 'o':
            print_object((NavaScriptObject *)value, descriptor + 1, &ancestors, 0);
            break;
        case '?':
            print_box((NavaScriptValue *)value, &ancestors, 0);
            break;
        case 'f':
            fputs("[Function]", stdout);
            break;
        case 'u':
            fputs("undefined", stdout);
            break;
        case 's': {
            const char *text = (const char *)value;
            fputs(text != NULL ? text : "null", stdout);
            break;
        }
        default:
            fputs("[unknown]", stdout);
            break;
        }
    }
    fputc('\n', stdout);
}
