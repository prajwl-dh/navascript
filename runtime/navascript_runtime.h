/* NavaScript runtime ABI.
 *
 * Memory model: the collector is precise. Compiled functions
 * register their live pointer cells through `navascript_gc_push_frame`, and
 * every heap allocation carries a typed layout so tracing never scans raw
 * stack words or non-pointer payload fields.
 */
#ifndef NAVASCRIPT_RUNTIME_H
#define NAVASCRIPT_RUNTIME_H

#include <stddef.h>
#include <stdint.h>

/* --------------------------- memory management -------------------------- */
typedef enum {
    NAVASCRIPT_GC_RAW = 0,   /* leaf bytes (strings, file buffers, test data) */
    NAVASCRIPT_GC_ARRAY = 1, /* NavaScriptArray followed by inline slots */
    NAVASCRIPT_GC_OBJECT = 2,/* NavaScriptObject followed by inline slots */
    NAVASCRIPT_GC_BOX = 3    /* NavaScriptValue tagged payload */
} NavaScriptGcKind;

void navascript_gc_init(void);
void navascript_gc_push_frame(void *const *cells, size_t count);
void navascript_gc_pop_frame(void);
void navascript_gc_add_global_root(void *cell);
void *navascript_gc_alloc(size_t bytes, NavaScriptGcKind kind, const uint8_t *pointer_flags);
int navascript_gc_is_array(void *pointer);
void *navascript_alloc(size_t bytes); /* raw leaf allocation (no traced pointers) */
void navascript_collect(void);
double navascript_live_bytes(void);
void navascript_runtime_error(const char *message);

/* --------------------------- stack exhaustion --------------------------- */
void navascript_stack_limit_init(void);
uintptr_t navascript_stack_floor(void);
uintptr_t navascript_current_sp(void);
void navascript_stack_overflow(void);

/* ------------------------------ numbers --------------------------------- */
void navascript_format_number(double value, char *buffer, size_t capacity);
char *navascript_number_to_string(double value);

/* -------------------------------- math ----------------------------------- */
double navascript_math_max(double left, double right);
double navascript_math_random(void);
double navascript_math_min(double left, double right);
double navascript_math_round(double value);
double navascript_math_abs(double value);
double navascript_math_floor(double value);
double navascript_math_ceil(double value);
double navascript_math_sqrt(double value);
double navascript_math_pow(double base, double exponent);

/* ------------------------------ bigints ---------------------------------- */
int64_t navascript_bigint_div(int64_t lhs, int64_t rhs);
int64_t navascript_bigint_mod(int64_t lhs, int64_t rhs);
int64_t navascript_bigint_pow(int64_t base, int64_t exponent);

/* ------------------------------ strings --------------------------------- */
char *navascript_string_concat(const char *left, const char *right);
int navascript_string_truthy(const char *string);
int navascript_string_equals(const char *left, const char *right);
int64_t navascript_string_length(const char *string);
char *navascript_string_char_at(const char *string, int64_t index);

/* ------------------------------ arrays ---------------------------------- */
typedef struct {
    int64_t length;
    int32_t pointer_slots; /* non-zero when slots hold traced pointers */
    int32_t reserved;
} NavaScriptArray;
#define NAVASCRIPT_ARRAY_SLOTS_OFFSET ((sizeof(NavaScriptArray) + 7u) & ~(size_t)7u)

NavaScriptArray *navascript_array_new(int64_t length, int32_t pointer_slots);
void navascript_array_set_f64(NavaScriptArray *array, int64_t index, double value);
double navascript_array_get_f64(NavaScriptArray *array, int64_t index);
void navascript_array_set_i64(NavaScriptArray *array, int64_t index, int64_t value);
int64_t navascript_array_get_i64(NavaScriptArray *array, int64_t index);
void navascript_array_set_bool(NavaScriptArray *array, int64_t index, int value);
int navascript_array_get_bool(NavaScriptArray *array, int64_t index);
void navascript_array_set_ptr(NavaScriptArray *array, int64_t index, void *value);
void *navascript_array_get_ptr(NavaScriptArray *array, int64_t index);
int64_t navascript_array_length(NavaScriptArray *array);
char *navascript_array_join_f64(NavaScriptArray *array, const char *separator);
char *navascript_array_join_i64(NavaScriptArray *array, const char *separator);
char *navascript_array_join_bool(NavaScriptArray *array, const char *separator);
char *navascript_array_join_ptr(NavaScriptArray *array, const char *separator);
NavaScriptArray *navascript_array_slice(NavaScriptArray *array, double begin, double end);
NavaScriptArray *navascript_array_concat(NavaScriptArray *left, NavaScriptArray *right);
NavaScriptArray *navascript_array_reverse(NavaScriptArray *array);
NavaScriptArray *navascript_array_range(double count);
NavaScriptArray *navascript_array_push_i64(NavaScriptArray *array, int64_t value);
NavaScriptArray *navascript_array_push_bool(NavaScriptArray *array, int value);
int navascript_array_includes_f64(NavaScriptArray *array, double value);
double navascript_array_index_of_f64(NavaScriptArray *array, double value);
int navascript_array_includes_i64(NavaScriptArray *array, int64_t value);
double navascript_array_index_of_i64(NavaScriptArray *array, int64_t value);
int navascript_array_includes_bool(NavaScriptArray *array, int value);
double navascript_array_index_of_bool(NavaScriptArray *array, int value);
int navascript_array_includes_ptr(NavaScriptArray *array, void *value);
double navascript_array_index_of_ptr(NavaScriptArray *array, void *value);
int navascript_array_includes_str(NavaScriptArray *array, const char *value);
double navascript_array_index_of_str(NavaScriptArray *array, const char *value);

/* ------------------------------ objects --------------------------------- */
typedef struct {
    int64_t count;
    const char *names; /* static NUL-separated field-name metadata */
} NavaScriptObject;
#define NAVASCRIPT_OBJECT_SLOTS_OFFSET ((sizeof(NavaScriptObject) + 7u) & ~(size_t)7u)

NavaScriptObject *navascript_object_new(int64_t count, const char *names,
                                        const uint8_t *pointer_flags);
void navascript_object_set_f64(NavaScriptObject *object, int64_t index, double value);
double navascript_object_get_f64(NavaScriptObject *object, int64_t index);
void navascript_object_set_i64(NavaScriptObject *object, int64_t index, int64_t value);
int64_t navascript_object_get_i64(NavaScriptObject *object, int64_t index);
void navascript_object_set_bool(NavaScriptObject *object, int64_t index, int value);
int navascript_object_get_bool(NavaScriptObject *object, int64_t index);
void navascript_object_set_ptr(NavaScriptObject *object, int64_t index, void *value);
void *navascript_object_get_ptr(NavaScriptObject *object, int64_t index);

/* ----------------------- tagged dynamic values -------------------------- */
typedef struct {
    int64_t tag; /* 0 number, 1 bigint, 2 boolean, 3 string, 4 object, 5 null, 6 undefined */
    union {
        double number;
        int64_t bigint;
        int32_t boolean;
        void *ref;
    } payload;
} NavaScriptValue;

NavaScriptValue *navascript_box_number(double value);
NavaScriptValue *navascript_box_bigint(int64_t value);
NavaScriptValue *navascript_box_bool(int32_t value);
NavaScriptValue *navascript_box_string(const char *value);
NavaScriptValue *navascript_box_ref(void *value);
NavaScriptValue *navascript_box_parsed_array(void *value);
NavaScriptValue *navascript_box_parsed_object(void *value);
NavaScriptValue *navascript_box_undefined(void);
NavaScriptValue *navascript_box_null(void);
double navascript_as_number(NavaScriptValue *value);
int64_t navascript_as_bigint(NavaScriptValue *value);
int32_t navascript_as_bool(NavaScriptValue *value);
const char *navascript_as_string(NavaScriptValue *value);
double navascript_tag_of(NavaScriptValue *value);
char *navascript_dynamic_to_string(NavaScriptValue *value);
double navascript_dynamic_to_number(NavaScriptValue *value);
void navascript_exit(double code);
void navascript_assert(int condition, const char *message);
void navascript_sleep(double milliseconds);
char *navascript_get_env(const char *name);
double navascript_date_now(void);
char *navascript_str_from_codes(NavaScriptArray *codes, int64_t mode);
NavaScriptValue *navascript_json_parse(const char *value);
int navascript_truthy(NavaScriptValue *value);
int navascript_dynamic_equals(NavaScriptValue *left, NavaScriptValue *right);
const char *navascript_typeof_tag(double tag);

/* ------------------------- stdlib / process I/O -------------------------- */
void navascript_init_io(int argc, char **argv);
char *navascript_read_file(const char *path);
void navascript_write_file(const char *path, const char *contents);
NavaScriptArray *navascript_get_argv(void);
char *navascript_str_slice(const char *value, double start, double end);
char *navascript_str_to_upper(const char *value);
char *navascript_str_to_lower(const char *value);
char *navascript_str_trim_both(const char *value);
char *navascript_str_trim_start(const char *value);
char *navascript_str_trim_end(const char *value);
double navascript_str_index_of_from(const char *value, const char *needle, double position);
int navascript_str_includes(const char *value, const char *needle, double position);
int navascript_str_starts_with(const char *value, const char *prefix, double position);
int navascript_str_ends_with(const char *value, const char *suffix, double position);
char *navascript_str_substring(const char *value, double start, double end);
char *navascript_str_repeat(const char *value, double count);
char *navascript_str_pad_start(const char *value, double target, const char *pad);
char *navascript_str_pad_end(const char *value, double target, const char *pad);
char *navascript_str_replace(const char *value, const char *search, const char *replacement);
char *navascript_str_replace_all(const char *value, const char *search, const char *replacement);
char *navascript_str_char_at(const char *value, double index);
NavaScriptArray *navascript_str_split(const char *value, const char *separator);
double navascript_parse_int(const char *value);
double navascript_parse_float(const char *value);
int navascript_is_nan(double value);
int navascript_is_finite(double value);
double navascript_str_index_of(const char *value, const char *needle);
double navascript_str_char_code_at(const char *value, double index);
double navascript_str_compare(const char *left, const char *right);
double navascript_char_class(double code);
int64_t navascript_number_index(double value);
NavaScriptArray *navascript_array_push_number(NavaScriptArray *array, double value);
NavaScriptArray *navascript_array_push_string(NavaScriptArray *array, const char *value);

/* ---------------------------- console.log ------------------------------- */
void navascript_console_log_f64(double value);
void navascript_console_log_i64(int64_t value);
void navascript_console_log_bool(int value);
void navascript_console_log_str(const char *value);
void navascript_console_log_value(void *value, const char *descriptor);
char *navascript_json_stringify(void *value, const char *descriptor);
char *navascript_bigint_to_string(int64_t value);
char *navascript_bool_to_string(int value);
double navascript_bool_to_number(int value);
double navascript_bigint_to_number(int64_t value);
double navascript_number_from_string(const char *value);
void navascript_console_error_f64(double value);
void navascript_console_error_i64(int64_t value);
void navascript_console_error_bool(int value);
void navascript_console_error_str(const char *value);
void navascript_console_error_value(void *value, const char *descriptor);

#endif
