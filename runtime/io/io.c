/* Standard-library builtins needed by a compiler written in NavaScript:
 * file I/O, process arguments, string helpers and array growth.
 * All buffers are GC-managed raw blocks (ADR-0036); callers must keep their
 * pointer arguments rooted while a runtime call can allocate.
 */
#include "navascript_runtime.h"

#include <ctype.h>
#include <errno.h>
#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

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

/* Tags 7/8: JSON.parse containers whose elements/fields are themselves
 * boxes. Distinct from tag 4 (opaque reference) so the serializer and
 * console printer can walk their contents. */
NavaScriptValue *navascript_box_parsed_array(void *value) {
    NavaScriptValue *boxed = navascript_box_alloc();
    boxed->tag = 7;
    boxed->payload.ref = value;
    return boxed;
}

NavaScriptValue *navascript_box_parsed_object(void *value) {
    NavaScriptValue *boxed = navascript_box_alloc();
    boxed->tag = 8;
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

/* JavaScript `typeof` name for a runtime tag (see navascript_tag_of). */
const char *navascript_typeof_tag(double tag) {
    switch ((int64_t)tag) {
    case 0:
        return "number";
    case 1:
        return "bigint";
    case 2:
        return "boolean";
    case 3:
        return "string";
    case 4:
    case 5:
    case 7:
    case 8:
        return "object";
    case 6:
        return "undefined";
    default:
        navascript_runtime_error("typeof: corrupt value tag");
        return "undefined";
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

/* ------------------------------ JSON.parse ------------------------------ */
/* Recursive-descent parser producing tagged boxes: scalars box directly,
 * arrays/objects box by reference (tag 4). Parsed-object field-name and
 * pointer-flag tables live in malloc memory for the process lifetime (the
 * object header references them without tracing), so they can never dangle;
 * the cost is bounded by the number of parsed objects. All syntax errors
 * are fatal runtime errors, like other runtime failures. */

typedef struct {
    const char *text;
    size_t pos;
    size_t length;
    int depth;
} JsonParser;

static void json_fail(JsonParser *parser, const char *message) {
    char buffer[96];
    snprintf(buffer, sizeof(buffer), "JSON parse error at offset %zu: %s",
             parser->pos, message);
    navascript_runtime_error(buffer);
}

static void json_skip_ws(JsonParser *parser) {
    while (parser->pos < parser->length) {
        char c = parser->text[parser->pos];
        if (c != ' ' && c != '\t' && c != '\n' && c != '\r') {
            return;
        }
        parser->pos += 1;
    }
}

static void json_expect(JsonParser *parser, char expected) {
    if (parser->pos >= parser->length || parser->text[parser->pos] != expected) {
        json_fail(parser, "unexpected character");
    }
    parser->pos += 1;
}

static void json_append_utf8(char *buffer, size_t *out, unsigned code) {
    if (code < 0x80) {
        buffer[(*out)++] = (char)code;
    } else if (code < 0x800) {
        buffer[(*out)++] = (char)(0xC0 | (code >> 6));
        buffer[(*out)++] = (char)(0x80 | (code & 0x3F));
    } else if (code < 0x10000) {
        buffer[(*out)++] = (char)(0xE0 | (code >> 12));
        buffer[(*out)++] = (char)(0x80 | ((code >> 6) & 0x3F));
        buffer[(*out)++] = (char)(0x80 | (code & 0x3F));
    } else {
        buffer[(*out)++] = (char)(0xF0 | (code >> 18));
        buffer[(*out)++] = (char)(0x80 | ((code >> 12) & 0x3F));
        buffer[(*out)++] = (char)(0x80 | ((code >> 6) & 0x3F));
        buffer[(*out)++] = (char)(0x80 | (code & 0x3F));
    }
}

static unsigned json_hex4(JsonParser *parser) {
    unsigned value = 0;
    for (int i = 0; i < 4; ++i) {
        if (parser->pos >= parser->length) {
            json_fail(parser, "truncated \\u escape");
        }
        char c = parser->text[parser->pos++];
        value *= 16;
        if (c >= '0' && c <= '9') {
            value += (unsigned)(c - '0');
        } else if (c >= 'a' && c <= 'f') {
            value += (unsigned)(c - 'a' + 10);
        } else if (c >= 'A' && c <= 'F') {
            value += (unsigned)(c - 'A' + 10);
        } else {
            json_fail(parser, "invalid \\u escape");
        }
    }
    return value;
}

/* Parse a string starting at the opening quote. Returns a GC buffer (or a
 * malloc buffer when `malloc_into` is set, for object key tables). */
static char *json_parse_string(JsonParser *parser, int malloc_into) {
    json_expect(parser, '"');
    size_t capacity = 32;
    size_t out = 0;
    char *buffer = (char *)malloc(capacity);
    if (buffer == NULL) {
        navascript_runtime_error("navascript: out of memory");
    }
    for (;;) {
        if (parser->pos >= parser->length) {
            free(buffer);
            json_fail(parser, "unterminated string");
        }
        unsigned char c = (unsigned char)parser->text[parser->pos++];
        if (c == '"') {
            break;
        }
        if (c < 0x20) {
            free(buffer);
            json_fail(parser, "control character in string");
        }
        if (out + 5 > capacity) {
            capacity *= 2;
            char *grown = (char *)realloc(buffer, capacity);
            if (grown == NULL) {
                free(buffer);
                navascript_runtime_error("navascript: out of memory");
            }
            buffer = grown;
        }
        if (c != '\\') {
            buffer[out++] = (char)c;
            continue;
        }
        if (parser->pos >= parser->length) {
            free(buffer);
            json_fail(parser, "unterminated escape");
        }
        char escape = parser->text[parser->pos++];
        switch (escape) {
        case '"': buffer[out++] = '"'; break;
        case '\\': buffer[out++] = '\\'; break;
        case '/': buffer[out++] = '/'; break;
        case 'b': buffer[out++] = '\b'; break;
        case 'f': buffer[out++] = '\f'; break;
        case 'n': buffer[out++] = '\n'; break;
        case 'r': buffer[out++] = '\r'; break;
        case 't': buffer[out++] = '\t'; break;
        case 'u': {
            unsigned code = json_hex4(parser);
            if (code >= 0xD800 && code <= 0xDBFF
                && parser->pos + 1 < parser->length
                && parser->text[parser->pos] == '\\'
                && parser->text[parser->pos + 1] == 'u') {
                parser->pos += 2;
                unsigned low = json_hex4(parser);
                if (low >= 0xDC00 && low <= 0xDFFF) {
                    code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                } else {
                    code = 0xFFFD;
                }
            } else if (code >= 0xD800 && code <= 0xDFFF) {
                code = 0xFFFD;
            }
            json_append_utf8(buffer, &out, code);
            break;
        }
        default:
            free(buffer);
            json_fail(parser, "invalid escape");
            break;
        }
    }
    buffer[out] = '\0';
    if (malloc_into) {
        return buffer;
    }
    char *result = (char *)navascript_alloc(out + 1);
    memcpy(result, buffer, out + 1);
    free(buffer);
    return result;
}

static NavaScriptValue *json_parse_value(JsonParser *parser);

static void json_expect_literal(JsonParser *parser, const char *literal) {
    size_t length = strlen(literal);
    if (parser->pos + length > parser->length
        || memcmp(parser->text + parser->pos, literal, length) != 0) {
        json_fail(parser, "invalid literal");
    }
    parser->pos += length;
}

static NavaScriptValue *json_parse_array(JsonParser *parser) {
    json_expect(parser, '[');
    NavaScriptValue **items = NULL;
    size_t count = 0;
    size_t capacity = 0;
    json_skip_ws(parser);
    if (parser->pos < parser->length && parser->text[parser->pos] == ']') {
        parser->pos += 1;
    } else {
        for (;;) {
            NavaScriptValue *item = json_parse_value(parser);
            if (count == capacity) {
                capacity = capacity == 0 ? 8 : capacity * 2;
                NavaScriptValue **grown = (NavaScriptValue **)realloc(
                    items, capacity * sizeof(NavaScriptValue *));
                if (grown == NULL) {
                    free(items);
                    navascript_runtime_error("navascript: out of memory");
                }
                items = grown;
            }
            items[count++] = item;
            json_skip_ws(parser);
            if (parser->pos < parser->length && parser->text[parser->pos] == ',') {
                parser->pos += 1;
                continue;
            }
            json_expect(parser, ']');
            break;
        }
    }
    NavaScriptArray *array = navascript_array_new((int64_t)count, 1);
    for (size_t i = 0; i < count; ++i) {
        navascript_array_set_ptr(array, (int64_t)i, items[i]);
    }
    free(items);
    return navascript_box_parsed_array(array);
}

static NavaScriptValue *json_parse_object(JsonParser *parser) {
    json_expect(parser, '{');
    char **keys = NULL;
    NavaScriptValue **values = NULL;
    size_t count = 0;
    size_t capacity = 0;
    json_skip_ws(parser);
    if (parser->pos < parser->length && parser->text[parser->pos] == '}') {
        parser->pos += 1;
    } else {
        for (;;) {
            json_skip_ws(parser);
            char *key = json_parse_string(parser, 1);
            json_skip_ws(parser);
            json_expect(parser, ':');
            NavaScriptValue *value = json_parse_value(parser);
            if (count == capacity) {
                capacity = capacity == 0 ? 8 : capacity * 2;
                char **grown_keys = (char **)realloc(keys, capacity * sizeof(char *));
                NavaScriptValue **grown_values = (NavaScriptValue **)realloc(
                    values, capacity * sizeof(NavaScriptValue *));
                if (grown_keys == NULL || grown_values == NULL) {
                    free(keys);
                    free(values);
                    navascript_runtime_error("navascript: out of memory");
                }
                keys = grown_keys;
                values = grown_values;
            }
            keys[count] = key;
            values[count] = value;
            ++count;
            json_skip_ws(parser);
            if (parser->pos < parser->length && parser->text[parser->pos] == ',') {
                parser->pos += 1;
                continue;
            }
            json_expect(parser, '}');
            break;
        }
    }
    size_t names_bytes = 1;
    for (size_t i = 0; i < count; ++i) {
        names_bytes += strlen(keys[i]) + 1;
    }
    char *names = (char *)malloc(names_bytes);
    uint8_t *flags = (uint8_t *)malloc(count == 0 ? 1 : count);
    if (names == NULL || flags == NULL) {
        free(keys);
        free(values);
        navascript_runtime_error("navascript: out of memory");
    }
    char *cursor = names;
    for (size_t i = 0; i < count; ++i) {
        size_t key_length = strlen(keys[i]);
        memcpy(cursor, keys[i], key_length + 1);
        cursor += key_length + 1;
        flags[i] = 1;
    }
    NavaScriptObject *object = navascript_object_new((int64_t)count, names, flags);
    for (size_t i = 0; i < count; ++i) {
        navascript_object_set_ptr(object, (int64_t)i, values[i]);
        free(keys[i]);
    }
    free(keys);
    free(values);
    return navascript_box_parsed_object(object);
}

static NavaScriptValue *json_parse_value(JsonParser *parser) {
    if (++parser->depth > 512) {
        json_fail(parser, "nesting too deep");
    }
    json_skip_ws(parser);
    NavaScriptValue *result = NULL;
    if (parser->pos >= parser->length) {
        json_fail(parser, "unexpected end of input");
    }
    char c = parser->text[parser->pos];
    if (c == '{') {
        result = json_parse_object(parser);
    } else if (c == '[') {
        result = json_parse_array(parser);
    } else if (c == '"') {
        result = navascript_box_string(json_parse_string(parser, 0));
    } else if (c == 't') {
        json_expect_literal(parser, "true");
        result = navascript_box_bool(1);
    } else if (c == 'f') {
        json_expect_literal(parser, "false");
        result = navascript_box_bool(0);
    } else if (c == 'n') {
        json_expect_literal(parser, "null");
        result = navascript_box_null();
    } else if (c == '-' || (c >= '0' && c <= '9')) {
        char *end = NULL;
        double number = strtod(parser->text + parser->pos, &end);
        if (end == parser->text + parser->pos) {
            json_fail(parser, "invalid number");
        }
        parser->pos = (size_t)(end - parser->text);
        result = navascript_box_number(number);
    } else {
        json_fail(parser, "unexpected character");
    }
    --parser->depth;
    return result;
}

NavaScriptValue *navascript_json_parse(const char *text) {
    if (text == NULL) {
        navascript_runtime_error("JSON.parse: null string");
    }
    JsonParser parser = {text, 0, strlen(text), 0};
    NavaScriptValue *result = json_parse_value(&parser);
    json_skip_ws(&parser);
    if (parser.pos != parser.length) {
        json_fail(&parser, "trailing characters after value");
    }
    return result;
}

/* ------------------------- utility globals ------------------------------ */

static void append_utf8(char *buffer, size_t *out, unsigned code) {
    json_append_utf8(buffer, out, code);
}

char *navascript_str_from_codes(NavaScriptArray *codes, int64_t mode) {
    if (codes == NULL) {
        navascript_runtime_error("String.fromCharCode: null codes");
    }
    size_t capacity = (size_t)codes->length * 4 + 1;
    char *buffer = (char *)malloc(capacity);
    if (buffer == NULL) {
        navascript_runtime_error("navascript: out of memory");
    }
    size_t out = 0;
    for (int64_t i = 0; i < codes->length; ++i) {
        double value = navascript_array_get_f64(codes, i);
        if (mode == 0) {
            unsigned code = isnan(value)
                ? 0u
                : (unsigned)((uint32_t)(int64_t)trunc(value) & 0xFFFFu);
            append_utf8(buffer, &out, code);
        } else {
            if (isnan(value) || isinf(value) || value < 0 || value > 1114111.0) {
                free(buffer);
                navascript_runtime_error("String.fromCodePoint: code point out of range");
            }
            unsigned code = (unsigned)trunc(value);
            if (code >= 0xD800 && code <= 0xDFFF) {
                free(buffer);
                navascript_runtime_error("String.fromCodePoint: lone surrogate");
            }
            append_utf8(buffer, &out, code);
        }
    }
    char *result = (char *)navascript_alloc(out + 1);
    memcpy(result, buffer, out + 1);
    free(buffer);
    return result;
}

static double js_full_number(const char *text) {
    /* JavaScript Number(string): trimmed full parse, empty is 0, junk is NaN. */
    while (isspace((unsigned char)*text)) {
        ++text;
    }
    if (*text == '\0') {
        return 0.0;
    }
    char *end = NULL;
    double value = strtod(text, &end);
    if (end == text) {
        return NAN;
    }
    while (isspace((unsigned char)*end)) {
        ++end;
    }
    return *end == '\0' ? value : NAN;
}

double navascript_dynamic_to_number(NavaScriptValue *value) {
    if (value == NULL) {
        return 0.0;
    }
    switch (value->tag) {
    case 0:
        return value->payload.number;
    case 1:
        return (double)value->payload.bigint;
    case 2:
        return value->payload.boolean ? 1.0 : 0.0;
    case 3: {
        const char *text = (const char *)value->payload.ref;
        return text == NULL ? NAN : js_full_number(text);
    }
    case 5:
        return 0.0;
    case 6:
        return NAN;
    default:
        return NAN;
    }
}

char *navascript_dynamic_to_string(NavaScriptValue *value) {
    if (value == NULL) {
        return navascript_string_concat("null", "");
    }
    switch (value->tag) {
    case 0:
        return navascript_number_to_string(value->payload.number);
    case 1: {
        char buffer[32];
        snprintf(buffer, sizeof(buffer), "%lld", (long long)value->payload.bigint);
        char *result = (char *)navascript_alloc(strlen(buffer) + 1);
        strcpy(result, buffer);
        return result;
    }
    case 2:
        return navascript_string_concat(value->payload.boolean ? "true" : "false", "");
    case 3: {
        const char *text = (const char *)value->payload.ref;
        return text == NULL ? navascript_string_concat("null", "") : (char *)text;
    }
    case 5:
        return navascript_string_concat("null", "");
    case 6:
        return navascript_string_concat("undefined", "");
    default:
        return navascript_string_concat("[object]", "");
    }
}

_Noreturn void navascript_exit(double code) {
    int64_t value = navascript_number_index(code);
    exit((int)(value & 0xFF));
}

void navascript_assert(int condition, const char *message) {
    if (!condition) {
        char buffer[512];
        snprintf(buffer, sizeof(buffer), "assertion failed: %s",
                 message != NULL ? message : "(no message)");
        navascript_runtime_error(buffer);
    }
}

void navascript_sleep(double milliseconds) {
    if (isnan(milliseconds) || milliseconds < 0) {
        navascript_runtime_error("sleep: negative or NaN duration");
    }
    struct timespec delay;
    double whole = trunc(milliseconds);
    delay.tv_sec = (time_t)(whole / 1000.0);
    delay.tv_nsec = (long)((whole - (double)delay.tv_sec * 1000.0) * 1000000.0);
    while (nanosleep(&delay, &delay) != 0) {
        if (errno != EINTR) {
            break;
        }
    }
}

char *navascript_get_env(const char *name) {
    if (name == NULL) {
        navascript_runtime_error("get_env: null name");
    }
    const char *value = getenv(name);
    if (value == NULL) {
        return NULL;
    }
    return navascript_string_concat(value, "");
}

double navascript_date_now(void) {
    struct timespec now;
    clock_gettime(CLOCK_REALTIME, &now);
    return (double)now.tv_sec * 1000.0 + (double)now.tv_nsec / 1000000.0;
}
