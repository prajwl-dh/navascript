/* String values are NUL-terminated GC-managed buffers; literals are LLVM globals. */
#include "navascript_runtime.h"

#include <ctype.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* JavaScript's Number#toString: the shortest decimal that round-trips, laid
 * out in positional form for magnitudes in [1e-6, 1e21) and scientific form
 * outside it. */
void navascript_format_number(double value, char *buffer, size_t capacity) {
    if (isnan(value)) {
        snprintf(buffer, capacity, "NaN");
        return;
    }
    if (isinf(value)) {
        snprintf(buffer, capacity, value < 0 ? "-Infinity" : "Infinity");
        return;
    }
    if (value == 0.0) {
        /* Both zeros print as "0", like JavaScript. */
        snprintf(buffer, capacity, "0");
        return;
    }

    /* Smallest number of significant digits that parses back exactly; the
     * loop leaves that rendering in `scientific` (17 digits always do). */
    char scientific[64];
    for (int digits = 1; digits <= 17; ++digits) {
        snprintf(scientific, sizeof(scientific), "%.*e", digits - 1, value);
        if (strtod(scientific, NULL) == value) {
            break;
        }
    }

    char digits[32];
    int count = 0;
    char *exponent_mark = strchr(scientific, 'e');
    if (exponent_mark == NULL) {
        snprintf(buffer, capacity, "%s", scientific);
        return;
    }
    for (char *cursor = scientific; cursor < exponent_mark; ++cursor) {
        if (isdigit((unsigned char)*cursor) && count < (int)sizeof(digits) - 1) {
            digits[count++] = *cursor;
        }
    }
    while (count > 1 && digits[count - 1] == '0') {
        --count;
    }
    digits[count] = '\0';
    int exponent = atoi(exponent_mark + 1);
    /* `n` is the position of the decimal point: value = 0.<digits> * 10^n. */
    int n = exponent + 1;

    char text[64];
    size_t length = 0;
    if (value < 0) {
        text[length++] = '-';
    }
    if (count <= n && n <= 21) {
        for (int index = 0; index < count; ++index) {
            text[length++] = digits[index];
        }
        for (int index = count; index < n; ++index) {
            text[length++] = '0';
        }
    } else if (0 < n && n <= 21) {
        for (int index = 0; index < n; ++index) {
            text[length++] = digits[index];
        }
        text[length++] = '.';
        for (int index = n; index < count; ++index) {
            text[length++] = digits[index];
        }
    } else if (-6 < n && n <= 0) {
        text[length++] = '0';
        text[length++] = '.';
        for (int index = 0; index < -n; ++index) {
            text[length++] = '0';
        }
        for (int index = 0; index < count; ++index) {
            text[length++] = digits[index];
        }
    } else {
        text[length++] = digits[0];
        if (count > 1) {
            text[length++] = '.';
            for (int index = 1; index < count; ++index) {
                text[length++] = digits[index];
            }
        }
        text[length++] = 'e';
        if (n - 1 >= 0) {
            text[length++] = '+';
        }
        length += (size_t)snprintf(text + length, sizeof(text) - length, "%d", n - 1);
    }
    text[length] = '\0';
    snprintf(buffer, capacity, "%s", text);
}

char *navascript_number_to_string(double value) {
    char buffer[64];
    navascript_format_number(value, buffer, sizeof(buffer));
    size_t length = strlen(buffer);
    char *result = (char *)navascript_alloc(length + 1);
    memcpy(result, buffer, length + 1);
    return result;
}

char *navascript_string_concat(const char *left, const char *right) {
    if (left == NULL || right == NULL) {
        navascript_runtime_error("string concatenation: null string");
    }
    size_t left_length = strlen(left);
    size_t right_length = strlen(right);
    if (right_length == SIZE_MAX || left_length > SIZE_MAX - right_length - 1) {
        navascript_runtime_error("string too large");
    }
    char *result = (char *)navascript_alloc(left_length + right_length + 1);
    memcpy(result, left, left_length);
    memcpy(result + left_length, right, right_length);
    result[left_length + right_length] = '\0';
    return result;
}

int navascript_string_truthy(const char *string) {
    /* JavaScript truthiness: only null and the empty string are falsy. */
    return string != NULL && string[0] != '\0';
}

int navascript_string_equals(const char *left, const char *right) {
    if (left == NULL || right == NULL) {
        return left == right;
    }
    return strcmp(left, right) == 0;
}

int64_t navascript_string_length(const char *string) {
    if (string == NULL) {
        navascript_runtime_error("string length: null string");
    }
    size_t length = strlen(string);
    if (length > (size_t)INT64_MAX) {
        navascript_runtime_error("string too large");
    }
    return (int64_t)length;
}

char *navascript_string_char_at(const char *string, int64_t index) {
    if (string == NULL) {
        navascript_runtime_error("string index: null string");
    }
    size_t length = strlen(string);
    if (index < 0 || (uint64_t)index >= (uint64_t)length) {
        navascript_runtime_error("string index out of bounds");
    }
    char *result = (char *)navascript_alloc(2);
    result[0] = string[index];
    result[1] = '\0';
    return result;
}

/* ------------------------- stdlib string methods ------------------------ */
/* Byte-oriented, like the rest of the string runtime: case mapping is ASCII
 * only, and indexes count bytes (documented in the language spec). */

static char *copy_range(const char *text, size_t start, size_t count) {
    char *result = (char *)navascript_alloc(count + 1);
    if (count > 0) {
        memcpy(result, text + start, count);
    }
    result[count] = '\0';
    return result;
}

static char *copy_string(const char *text) {
    return copy_range(text, 0, strlen(text));
}

/* JavaScript ToIntegerOrInfinity, clamped for byte indexing: NaN becomes 0,
 * infinities saturate to the int64 extremes. */
static int64_t js_integer(double value) {
    if (isnan(value)) {
        return 0;
    }
    if (isinf(value)) {
        return value > 0 ? INT64_MAX : INT64_MIN;
    }
    double truncated = trunc(value);
    if (truncated >= 9223372036854775808.0) {
        return INT64_MAX;
    }
    if (truncated < -9223372036854775808.0) {
        return INT64_MIN;
    }
    return (int64_t)truncated;
}

static size_t clamped_index(double value, size_t length) {
    int64_t index = js_integer(value);
    if (index < 0) {
        return 0;
    }
    if (index > (int64_t)length) {
        return length;
    }
    return (size_t)index;
}

static void require_string(const char *text, const char *name) {
    if (text == NULL) {
        navascript_runtime_error(name);
    }
}

char *navascript_str_to_upper(const char *text) {
    require_string(text, "toUpperCase: null string");
    size_t length = strlen(text);
    char *result = copy_range(text, 0, length);
    for (size_t i = 0; i < length; ++i) {
        unsigned char c = (unsigned char)result[i];
        if (c >= 'a' && c <= 'z') {
            result[i] = (char)(c - 'a' + 'A');
        }
    }
    return result;
}

char *navascript_str_to_lower(const char *text) {
    require_string(text, "toLowerCase: null string");
    size_t length = strlen(text);
    char *result = copy_range(text, 0, length);
    for (size_t i = 0; i < length; ++i) {
        unsigned char c = (unsigned char)result[i];
        if (c >= 'A' && c <= 'Z') {
            result[i] = (char)(c - 'A' + 'a');
        }
    }
    return result;
}

/* mode: 0 = both ends, 1 = start only, 2 = end only. */
static char *trim_impl(const char *text, int mode) {
    require_string(text, "trim: null string");
    size_t length = strlen(text);
    size_t start = 0;
    size_t end = length;
    if (mode == 0 || mode == 1) {
        while (start < end && isspace((unsigned char)text[start])) {
            ++start;
        }
    }
    if (mode == 0 || mode == 2) {
        while (end > start && isspace((unsigned char)text[end - 1])) {
            --end;
        }
    }
    return copy_range(text, start, end - start);
}

int navascript_str_includes(const char *text, const char *needle, double position) {
    require_string(text, "includes: null string");
    require_string(needle, "includes: null argument");
    size_t length = strlen(text);
    size_t from = clamped_index(position, length);
    return strstr(text + from, needle) != NULL;
}

int navascript_str_starts_with(const char *text, const char *prefix, double position) {
    require_string(text, "startsWith: null string");
    require_string(prefix, "startsWith: null argument");
    size_t length = strlen(text);
    size_t from = clamped_index(position, length);
    size_t prefix_length = strlen(prefix);
    return from + prefix_length <= length
        && memcmp(text + from, prefix, prefix_length) == 0;
}

int navascript_str_ends_with(const char *text, const char *suffix, double position) {
    require_string(text, "endsWith: null string");
    require_string(suffix, "endsWith: null argument");
    size_t length = strlen(text);
    size_t end = clamped_index(position, length);
    size_t suffix_length = strlen(suffix);
    return suffix_length <= end
        && memcmp(text + end - suffix_length, suffix, suffix_length) == 0;
}

char *navascript_str_substring(const char *text, double start_value, double end_value) {
    require_string(text, "substring: null string");
    size_t length = strlen(text);
    size_t start = clamped_index(start_value, length);
    size_t end = clamped_index(end_value, length);
    if (end < start) {
        size_t swap = start;
        start = end;
        end = swap;
    }
    return copy_range(text, start, end - start);
}

char *navascript_str_repeat(const char *text, double count_value) {
    require_string(text, "repeat: null string");
    if (isnan(count_value) || isinf(count_value) || count_value < 0) {
        navascript_runtime_error("repeat count must be a non-negative finite number");
    }
    int64_t count = js_integer(count_value);
    size_t length = strlen(text);
    if (count > 0 && length > 0
        && (uint64_t)count > (uint64_t)((SIZE_MAX - 1) / length)) {
        navascript_runtime_error("string too large");
    }
    size_t total = length * (size_t)count;
    char *result = (char *)navascript_alloc(total + 1);
    for (int64_t i = 0; i < count; ++i) {
        memcpy(result + (size_t)i * length, text, length);
    }
    result[total] = '\0';
    return result;
}

static char *pad_impl(const char *text, double target_value, const char *pad, int at_start) {
    require_string(text, "pad: null string");
    require_string(pad, "pad: null padding string");
    size_t length = strlen(text);
    int64_t wanted = js_integer(target_value);
    size_t target = wanted > (int64_t)length ? (size_t)wanted : length;
    if (target <= length || pad[0] == '\0') {
        return copy_string(text);
    }
    size_t pad_length = strlen(pad);
    size_t needed = target - length;
    char *result = (char *)navascript_alloc(target + 1);
    char *padding = at_start ? result : result + length;
    for (size_t i = 0; i < needed; ++i) {
        padding[i] = pad[i % pad_length];
    }
    if (at_start) {
        memcpy(result + needed, text, length);
    } else {
        memcpy(result, text, length);
    }
    result[target] = '\0';
    return result;
}

char *navascript_str_pad_start(const char *text, double target, const char *pad) {
    return pad_impl(text, target, pad, 1);
}

char *navascript_str_pad_end(const char *text, double target, const char *pad) {
    return pad_impl(text, target, pad, 0);
}

static char *replace_impl(const char *text, const char *search,
                          const char *replacement, int all) {
    require_string(text, "replace: null string");
    require_string(search, "replace: null search string");
    require_string(replacement, "replace: null replacement string");
    size_t length = strlen(text);
    size_t search_length = strlen(search);
    size_t replacement_length = strlen(replacement);
    if (search_length == 0) {
        /* JavaScript inserts the replacement at every gap (all) or the front. */
        size_t gaps = all ? length + 1 : 1;
        if (gaps > 0 && replacement_length > (SIZE_MAX - length - 1) / gaps) {
            navascript_runtime_error("string too large");
        }
        size_t total = length + gaps * replacement_length;
        char *result = (char *)navascript_alloc(total + 1);
        size_t out = 0;
        for (size_t i = 0; i <= length; ++i) {
            if (all || i == 0) {
                memcpy(result + out, replacement, replacement_length);
                out += replacement_length;
            }
            if (i < length) {
                result[out++] = text[i];
            }
        }
        result[total] = '\0';
        return result;
    }
    size_t occurrences = 0;
    for (size_t at = 0; at + search_length <= length;) {
        if (memcmp(text + at, search, search_length) == 0) {
            ++occurrences;
            if (!all) {
                break;
            }
            at += search_length;
        } else {
            ++at;
        }
    }
    if (occurrences == 0) {
        return copy_string(text);
    }
    size_t removed = occurrences * search_length;
    if (replacement_length > search_length
        && occurrences > (SIZE_MAX - length) / (replacement_length - search_length)) {
        navascript_runtime_error("string too large");
    }
    size_t total = length - removed + occurrences * replacement_length;
    char *result = (char *)navascript_alloc(total + 1);
    size_t out = 0;
    size_t at = 0;
    while (at < length) {
        if (at + search_length <= length
            && memcmp(text + at, search, search_length) == 0) {
            memcpy(result + out, replacement, replacement_length);
            out += replacement_length;
            at += search_length;
            if (!all) {
                memcpy(result + out, text + at, length - at);
                out += length - at;
                break;
            }
        } else {
            result[out++] = text[at++];
        }
    }
    result[total] = '\0';
    return result;
}

char *navascript_str_replace(const char *text, const char *search,
                             const char *replacement) {
    return replace_impl(text, search, replacement, 0);
}

char *navascript_str_replace_all(const char *text, const char *search,
                                 const char *replacement) {
    return replace_impl(text, search, replacement, 1);
}

char *navascript_str_char_at(const char *text, double index_value) {
    require_string(text, "charAt: null string");
    size_t length = strlen(text);
    int64_t index = js_integer(index_value);
    if (index < 0 || (uint64_t)index >= (uint64_t)length) {
        return copy_range(text, 0, 0);
    }
    return copy_range(text, (size_t)index, 1);
}

NavaScriptArray *navascript_str_split(const char *text, const char *separator) {
    require_string(text, "split: null string");
    require_string(separator, "split: null separator");
    size_t length = strlen(text);
    size_t separator_length = strlen(separator);
    size_t count = 1;
    if (separator_length == 0) {
        count = length;
    } else {
        for (size_t at = 0; at + separator_length <= length;) {
            if (memcmp(text + at, separator, separator_length) == 0) {
                ++count;
                at += separator_length;
            } else {
                ++at;
            }
        }
    }
    NavaScriptArray *result = navascript_array_new((int64_t)count, 1);
    int64_t slot = 0;
    if (separator_length == 0) {
        for (size_t i = 0; i < length; ++i) {
            navascript_array_set_ptr(result, slot++, copy_range(text, i, 1));
        }
        return result;
    }
    size_t start = 0;
    size_t at = 0;
    while (at + separator_length <= length) {
        if (memcmp(text + at, separator, separator_length) == 0) {
            navascript_array_set_ptr(result, slot++, copy_range(text, start, at - start));
            at += separator_length;
            start = at;
        } else {
            ++at;
        }
    }
    navascript_array_set_ptr(result, slot, copy_range(text, start, length - start));
    return result;
}

char *navascript_str_trim_both(const char *text) {
    return trim_impl(text, 0);
}

char *navascript_str_trim_start(const char *text) {
    return trim_impl(text, 1);
}

char *navascript_str_trim_end(const char *text) {
    return trim_impl(text, 2);
}

double navascript_str_index_of_from(const char *text, const char *needle, double position) {
    require_string(text, "indexOf: null string");
    require_string(needle, "indexOf: null argument");
    size_t length = strlen(text);
    size_t from = clamped_index(position, length);
    const char *found = strstr(text + from, needle);
    return found == NULL ? -1.0 : (double)(from + (size_t)(found - (text + from)));
}

/* ------------------------- numeric conversions -------------------------- */

double navascript_parse_int(const char *text) {
    require_string(text, "parseInt: null string");
    const char *cursor = text;
    while (isspace((unsigned char)*cursor)) {
        ++cursor;
    }
    int negative = 0;
    if (*cursor == '+' || *cursor == '-') {
        negative = *cursor == '-';
        ++cursor;
    }
    unsigned base = 10;
    if (cursor[0] == '0' && (cursor[1] == 'x' || cursor[1] == 'X')) {
        base = 16;
        cursor += 2;
    }
    double value = 0;
    int any = 0;
    for (;;) {
        char c = *cursor;
        unsigned digit;
        if (c >= '0' && c <= '9') {
            digit = (unsigned)(c - '0');
        } else if (c >= 'a' && c <= 'f') {
            digit = (unsigned)(c - 'a' + 10);
        } else if (c >= 'A' && c <= 'F') {
            digit = (unsigned)(c - 'A' + 10);
        } else {
            break;
        }
        if (digit >= base) {
            break;
        }
        value = value * (double)base + (double)digit;
        any = 1;
        ++cursor;
    }
    if (!any) {
        return NAN;
    }
    return negative ? -value : value;
}

double navascript_parse_float(const char *text) {
    require_string(text, "parseFloat: null string");
    char *end = NULL;
    double value = strtod(text, &end);
    return end == text ? NAN : value;
}

int navascript_is_nan(double value) {
    return isnan(value) != 0;
}

int navascript_is_finite(double value) {
    return isfinite(value) != 0;
}

/* ----------------------- conversion helpers ----------------------------- */

char *navascript_bigint_to_string(int64_t value) {
    char buffer[32];
    snprintf(buffer, sizeof(buffer), "%lld", (long long)value);
    char *result = (char *)navascript_alloc(strlen(buffer) + 1);
    strcpy(result, buffer);
    return result;
}

char *navascript_bool_to_string(int value) {
    return copy_string(value ? "true" : "false");
}

double navascript_bool_to_number(int value) {
    return value != 0 ? 1.0 : 0.0;
}

double navascript_bigint_to_number(int64_t value) {
    return (double)value;
}

double navascript_number_from_string(const char *text) {
    require_string(text, "Number: null string");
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
