/* String values are NUL-terminated GC-managed buffers; literals are LLVM globals. */
#include "navascript_runtime.h"

#include <ctype.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void navascript_format_number(double value, char *buffer, size_t capacity) {
    char general[64];

    if (isnan(value)) {
        snprintf(buffer, capacity, "NaN");
        return;
    }
    if (isinf(value)) {
        snprintf(buffer, capacity, value < 0 ? "-Infinity" : "Infinity");
        return;
    }
    if (fabs(value) <= 9e18 && value == trunc(value)) {
        snprintf(buffer, capacity, "%lld", (long long)value);
        return;
    }

    snprintf(general, sizeof(general), "%.15g", value);
    char *exponent = strchr(general, 'e');
    if (exponent == NULL) {
        snprintf(buffer, capacity, "%s", general);
        return;
    }

    int power = atoi(exponent + 1);
    double magnitude = fabs(value);
    if (magnitude < 1e-6 || magnitude >= 1e21) {
        snprintf(buffer, capacity, "%s", general);
        return;
    }

    int digits = 0;
    for (char *cursor = general; cursor < exponent; ++cursor) {
        if (isdigit((unsigned char)*cursor)) {
            ++digits;
        }
    }
    int precision = digits - (power + 1);
    if (precision < 0) {
        precision = 0;
    }
    if (precision > 17) {
        precision = 17;
    }
    snprintf(buffer, capacity, "%.*f", precision, value);
    size_t length = strlen(buffer);
    while (length > 0 && buffer[length - 1] == '0') {
        buffer[--length] = '\0';
    }
    if (length > 0 && buffer[length - 1] == '.') {
        buffer[--length] = '\0';
    }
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
