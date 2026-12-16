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
