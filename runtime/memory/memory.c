/* Precise mark-sweep memory manager (ADR-0036).
 *
 * Compiled code registers the addresses of every pointer-valued cell that is
 * live in a function frame via `navascript_gc_push_frame`. Heap blocks carry
 * a typed layout descriptor: arrays know whether their slots contain
 * pointers, objects carry a per-field pointer mask, boxes trace their tagged
 * payload, and leaf buffers (strings, file data) are never scanned. Nothing
 * here inspects arbitrary stack words, registers or non-pointer payloads.
 *
 * Collection is non-moving and runs both on explicit `collect()` calls and
 * automatically at allocation safe points when the heap grows past a
 * liveliness-adjusted threshold. Freed blocks are recycled through a free
 * list inside growable chunks with adjacent free blocks coalesced during
 * sweep, so addresses stay stable and memory is reused without unbounded
 * heap growth.
 */
#include "navascript_runtime.h"

#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define NAVASCRIPT_INITIAL_CHUNK (1u * 1024u * 1024u)
#define NAVASCRIPT_MAX_CHUNK (64u * 1024u * 1024u)
#define NAVASCRIPT_ALIGNMENT 16u
#define NAVASCRIPT_MIN_REMAINDER 16u
#define NAVASCRIPT_BLOCK_MAGIC UINT64_C(0x4e41564153435249) /* "NAVASCRI" */
#define NAVASCRIPT_GC_INITIAL_THRESHOLD (8u * 1024u * 1024u)

typedef struct NavaScriptChunk {
    struct NavaScriptChunk *next;
    unsigned char *data;
    size_t capacity;
    size_t used;
} NavaScriptChunk;

typedef struct NavaScriptGcBlock {
    struct NavaScriptGcBlock *next;
    size_t payload_size;
    uint64_t magic;
    const uint8_t *pointer_flags;
    uint32_t kind;
    uint32_t marked;
    unsigned char padding[8];
    unsigned char payload[];
} NavaScriptGcBlock;

_Static_assert(sizeof(NavaScriptGcBlock) % NAVASCRIPT_ALIGNMENT == 0,
               "GC block header must preserve payload alignment");

typedef struct {
    void **keys;
    size_t capacity;
    size_t count;
} NavaScriptPointerMap;

typedef struct {
    NavaScriptGcBlock **items;
    size_t count;
    size_t capacity;
} NavaScriptMarkStack;

typedef struct {
    void *const *cells;
    size_t count;
} NavaScriptRootFrame;

static NavaScriptChunk *navascript_chunks = NULL;
static size_t navascript_next_capacity = NAVASCRIPT_INITIAL_CHUNK;
static NavaScriptGcBlock *navascript_blocks = NULL;
static NavaScriptGcBlock *navascript_free_blocks = NULL;
static size_t navascript_live_total = 0;
static size_t navascript_bytes_since_collection = 0;
static size_t navascript_next_collection_threshold = NAVASCRIPT_GC_INITIAL_THRESHOLD;
static int navascript_gc_ready = 0;
static int navascript_collecting = 0;

static NavaScriptPointerMap navascript_pointer_map = {NULL, 0, 0};
static NavaScriptMarkStack navascript_mark_stack = {NULL, 0, 0};
static NavaScriptRootFrame *navascript_root_frames = NULL;
static size_t navascript_root_frame_count = 0;
static size_t navascript_root_frame_capacity = 0;
static void **navascript_global_roots = NULL;
static size_t navascript_global_root_count = 0;
static size_t navascript_global_root_capacity = 0;

static void navascript_gc_oom(void) {
    fputs("navascript: out of memory\n", stderr);
    exit(1);
}

static void navascript_gc_ensure_ready(void) {
    navascript_gc_ready = 1;
}

void navascript_gc_init(void) {
    navascript_gc_ensure_ready();
}

static size_t navascript_pointer_hash(const void *pointer) {
    uint64_t bits = (uint64_t)(uintptr_t)pointer;
    bits ^= bits >> 33;
    bits *= UINT64_C(0xff51afd7ed558ccd);
    bits ^= bits >> 33;
    bits *= UINT64_C(0xc4ceb9fe1a85ec53);
    bits ^= bits >> 33;
    return (size_t)bits;
}

static void navascript_pointer_map_reserve(NavaScriptPointerMap *map, size_t needed) {
    /* Keep the load factor at or below one half; comparing against
     * capacity / 2 avoids overflow in multiplication on huge maps. */
    if (map->capacity != 0 && needed <= map->capacity / 2) {
        return;
    }
    size_t capacity = map->capacity == 0 ? 256 : map->capacity;
    while (capacity / 2 < needed) {
        if (capacity > SIZE_MAX / sizeof(void *)
            || capacity > SIZE_MAX / 2) {
            navascript_gc_oom();
        }
        capacity *= 2;
    }
    if (capacity > SIZE_MAX / sizeof(void *)) {
        navascript_gc_oom();
    }
    void **keys = (void **)calloc(capacity, sizeof(void *));
    if (keys == NULL) {
        navascript_gc_oom();
    }
    for (size_t index = 0; index < map->capacity; ++index) {
        void *key = map->keys[index];
        if (key == NULL) {
            continue;
        }
        size_t slot = navascript_pointer_hash(key) & (capacity - 1);
        while (keys[slot] != NULL) {
            slot = (slot + 1) & (capacity - 1);
        }
        keys[slot] = key;
    }
    free(map->keys);
    map->keys = keys;
    map->capacity = capacity;
}

static void navascript_pointer_map_insert(NavaScriptPointerMap *map, void *payload) {
    navascript_pointer_map_reserve(map, map->count + 1);
    size_t mask = map->capacity - 1;
    size_t slot = navascript_pointer_hash(payload) & mask;
    while (map->keys[slot] != NULL) {
        if (map->keys[slot] == payload) {
            navascript_runtime_error("internal GC error: duplicate live block");
        }
        slot = (slot + 1) & mask;
    }
    map->keys[slot] = payload;
    map->count += 1;
}

static int navascript_pointer_map_contains(const NavaScriptPointerMap *map,
                                           const void *pointer) {
    if (map->capacity == 0) {
        return 0;
    }
    size_t mask = map->capacity - 1;
    size_t slot = navascript_pointer_hash(pointer) & mask;
    while (map->keys[slot] != NULL) {
        if (map->keys[slot] == (void *)pointer) {
            return 1;
        }
        slot = (slot + 1) & mask;
    }
    return 0;
}

static NavaScriptGcBlock *navascript_block_from_payload(const void *payload) {
    return (NavaScriptGcBlock *)((const unsigned char *)payload
                                 - offsetof(NavaScriptGcBlock, payload));
}

static void navascript_mark_push(NavaScriptGcBlock *block) {
    if (navascript_mark_stack.count == navascript_mark_stack.capacity) {
        size_t capacity = navascript_mark_stack.capacity == 0
                              ? 256
                              : navascript_mark_stack.capacity * 2;
        if (capacity < navascript_mark_stack.capacity
            || capacity > SIZE_MAX / sizeof(NavaScriptGcBlock *)) {
            navascript_gc_oom();
        }
        NavaScriptGcBlock **items = (NavaScriptGcBlock **)realloc(
            navascript_mark_stack.items, capacity * sizeof(NavaScriptGcBlock *));
        if (items == NULL) {
            navascript_gc_oom();
        }
        navascript_mark_stack.items = items;
        navascript_mark_stack.capacity = capacity;
    }
    navascript_mark_stack.items[navascript_mark_stack.count] = block;
    navascript_mark_stack.count = navascript_mark_stack.count + 1;
}

static void navascript_mark_pointer(const void *pointer) {
    if (pointer == NULL) {
        return;
    }
    if (!navascript_pointer_map_contains(&navascript_pointer_map, pointer)) {
        return;
    }
    NavaScriptGcBlock *block = navascript_block_from_payload(pointer);
    if (block->magic != NAVASCRIPT_BLOCK_MAGIC) {
        navascript_runtime_error("internal GC error: corrupt pointer map");
    }
    if (!block->marked) {
        block->marked = 1;
        navascript_mark_push(block);
    }
}

static void navascript_trace_block(NavaScriptGcBlock *block) {
    switch ((NavaScriptGcKind)block->kind) {
    case NAVASCRIPT_GC_RAW:
        return;
    case NAVASCRIPT_GC_ARRAY: {
        NavaScriptArray *array = (NavaScriptArray *)block->payload;
        if (!array->pointer_slots) {
            return;
        }
        void **slots = (void **)(block->payload + NAVASCRIPT_ARRAY_SLOTS_OFFSET);
        for (int64_t index = 0; index < array->length; ++index) {
            navascript_mark_pointer(slots[index]);
        }
        return;
    }
    case NAVASCRIPT_GC_OBJECT: {
        NavaScriptObject *object = (NavaScriptObject *)block->payload;
        if (block->pointer_flags == NULL) {
            return;
        }
        void **slots = (void **)(block->payload + NAVASCRIPT_OBJECT_SLOTS_OFFSET);
        for (int64_t index = 0; index < object->count; ++index) {
            if (block->pointer_flags[index]) {
                navascript_mark_pointer(slots[index]);
            }
        }
        return;
    }
    case NAVASCRIPT_GC_BOX: {
        NavaScriptValue *box = (NavaScriptValue *)block->payload;
        if (box->tag == 3 || box->tag == 4 || box->tag == 7 || box->tag == 8) {
            navascript_mark_pointer(box->payload.ref);
        }
        return;
    }
    }
    navascript_runtime_error("internal GC error: unknown block kind");
}

static NavaScriptChunk *navascript_add_chunk(size_t minimum) {
    size_t capacity = navascript_next_capacity;
    if (capacity < minimum) {
        capacity = minimum;
    }
    if (capacity > NAVASCRIPT_MAX_CHUNK && minimum <= NAVASCRIPT_MAX_CHUNK) {
        capacity = NAVASCRIPT_MAX_CHUNK;
    }
    if (capacity > SIZE_MAX - sizeof(NavaScriptChunk) - NAVASCRIPT_ALIGNMENT) {
        navascript_gc_oom();
    }
    NavaScriptChunk *chunk = (NavaScriptChunk *)malloc(
        sizeof(NavaScriptChunk) + NAVASCRIPT_ALIGNMENT + capacity);
    if (chunk == NULL) {
        navascript_gc_oom();
    }
    uintptr_t raw = (uintptr_t)(chunk + 1);
    uintptr_t aligned = (raw + (NAVASCRIPT_ALIGNMENT - 1))
                        & ~(uintptr_t)(NAVASCRIPT_ALIGNMENT - 1);
    chunk->next = navascript_chunks;
    chunk->data = (unsigned char *)aligned;
    chunk->capacity = capacity;
    chunk->used = 0;
    navascript_chunks = chunk;
    if (navascript_next_capacity < NAVASCRIPT_MAX_CHUNK) {
        navascript_next_capacity *= 2;
        if (navascript_next_capacity > NAVASCRIPT_MAX_CHUNK) {
            navascript_next_capacity = NAVASCRIPT_MAX_CHUNK;
        }
    }
    return chunk;
}

static NavaScriptGcBlock *navascript_carve_block(size_t aligned) {
    size_t total = sizeof(NavaScriptGcBlock) + aligned;
    if (total < aligned) {
        navascript_runtime_error("allocation too large");
    }
    if (navascript_chunks == NULL
        || navascript_chunks->used > navascript_chunks->capacity
        || total > navascript_chunks->capacity - navascript_chunks->used) {
        navascript_add_chunk(total);
    }
    NavaScriptGcBlock *block = (NavaScriptGcBlock *)(
        navascript_chunks->data + navascript_chunks->used);
    navascript_chunks->used += total;
    return block;
}

static NavaScriptGcBlock *navascript_take_free(size_t aligned) {
    NavaScriptGcBlock **link = &navascript_free_blocks;
    while (*link != NULL) {
        NavaScriptGcBlock *block = *link;
        if (block->payload_size >= aligned) {
            *link = block->next;
            size_t remaining = block->payload_size - aligned;
            if (remaining >= sizeof(NavaScriptGcBlock) + NAVASCRIPT_MIN_REMAINDER) {
                NavaScriptGcBlock *rest =
                    (NavaScriptGcBlock *)(block->payload + aligned);
                rest->payload_size = remaining - sizeof(NavaScriptGcBlock);
                rest->magic = 0;
                rest->kind = 0;
                rest->marked = 0;
                rest->pointer_flags = NULL;
                rest->next = navascript_free_blocks;
                navascript_free_blocks = rest;
                block->payload_size = aligned;
            }
            return block;
        }
        link = &block->next;
    }
    return NULL;
}

/* Finish a run of physically adjacent free blocks by turning its first
 * header into one coalesced free block covering the whole run. */
static void navascript_link_free_run(NavaScriptGcBlock *run, size_t run_bytes) {
    if (run == NULL) {
        return;
    }
    run->payload_size = run_bytes - sizeof(NavaScriptGcBlock);
    run->magic = 0;
    run->kind = 0;
    run->marked = 0;
    run->pointer_flags = NULL;
    run->next = navascript_free_blocks;
    navascript_free_blocks = run;
}

static void navascript_collect_internal(void) {
    navascript_gc_ensure_ready();
    if (navascript_collecting) {
        return;
    }
    navascript_collecting = 1;
    for (NavaScriptGcBlock *block = navascript_blocks; block != NULL;
         block = block->next) {
        block->marked = 0;
    }
    navascript_mark_stack.count = 0;
    for (size_t frame = 0; frame < navascript_root_frame_count; ++frame) {
        NavaScriptRootFrame *root_frame = &navascript_root_frames[frame];
        for (size_t index = 0; index < root_frame->count; ++index) {
            void **cell = (void **)root_frame->cells[index];
            if (cell != NULL) {
                navascript_mark_pointer(*cell);
            }
        }
    }
    for (size_t index = 0; index < navascript_global_root_count; ++index) {
        void **cell = (void **)navascript_global_roots[index];
        if (cell != NULL) {
            navascript_mark_pointer(*cell);
        }
    }
    while (navascript_mark_stack.count > 0) {
        navascript_mark_stack.count -= 1;
        NavaScriptGcBlock *block =
            navascript_mark_stack.items[navascript_mark_stack.count];
        navascript_trace_block(block);
    }

    // Walk every chunk physically to rebuild the live list, free list and
    // pointer map. Consecutive free blocks are coalesced into one span so
    // fragmentation cannot prevent a later larger allocation from reusing
    // them, and a carried-over free block can only have magic == 0.
    navascript_blocks = NULL;
    navascript_free_blocks = NULL;
    navascript_live_total = 0;
    if (navascript_pointer_map.keys != NULL) {
        memset(navascript_pointer_map.keys, 0,
               navascript_pointer_map.capacity * sizeof(void *));
        navascript_pointer_map.count = 0;
    }
    for (NavaScriptChunk *chunk = navascript_chunks; chunk != NULL;
         chunk = chunk->next) {
        unsigned char *cursor = chunk->data;
        unsigned char *end = chunk->data + chunk->used;
        NavaScriptGcBlock *run = NULL;
        size_t run_bytes = 0;
        while (cursor < end) {
            if ((size_t)(end - cursor) < sizeof(NavaScriptGcBlock)) {
                navascript_runtime_error("internal GC error: corrupt chunk layout");
            }
            NavaScriptGcBlock *block = (NavaScriptGcBlock *)cursor;
            size_t remaining = (size_t)(end - cursor) - sizeof(NavaScriptGcBlock);
            if (block->payload_size < NAVASCRIPT_ALIGNMENT
                || block->payload_size % NAVASCRIPT_ALIGNMENT != 0
                || block->payload_size > remaining) {
                navascript_runtime_error("internal GC error: corrupt block layout");
            }
            size_t total = sizeof(NavaScriptGcBlock) + block->payload_size;
            if (block->magic == NAVASCRIPT_BLOCK_MAGIC && block->marked) {
                navascript_link_free_run(run, run_bytes);
                run = NULL;
                run_bytes = 0;
                block->marked = 0;
                block->next = navascript_blocks;
                navascript_blocks = block;
                if (navascript_live_total > SIZE_MAX - block->payload_size) {
                    navascript_runtime_error("internal GC error: live byte overflow");
                }
                navascript_live_total += block->payload_size;
                navascript_pointer_map_insert(&navascript_pointer_map, block->payload);
            } else {
                block->magic = 0;
                if (run == NULL) {
                    run = block;
                    run_bytes = 0;
                }
                run_bytes += total;
            }
            cursor += total;
        }
        navascript_link_free_run(run, run_bytes);
    }

    navascript_bytes_since_collection = 0;
    size_t threshold = NAVASCRIPT_GC_INITIAL_THRESHOLD;
    if (navascript_live_total > SIZE_MAX / 2) {
        threshold = SIZE_MAX;
    } else {
        size_t doubled = navascript_live_total * 2;
        if (doubled > threshold) {
            threshold = doubled;
        }
    }
    navascript_next_collection_threshold = threshold;
    navascript_collecting = 0;
}

void navascript_collect(void) {
    navascript_collect_internal();
}

double navascript_live_bytes(void) {
    return (double)navascript_live_total;
}

void navascript_gc_push_frame(void *const *cells, size_t count) {
    navascript_gc_ensure_ready();
    if (count > 0 && cells == NULL) {
        navascript_runtime_error("GC frame: missing root cells");
    }
    if (navascript_root_frame_count == navascript_root_frame_capacity) {
        size_t capacity = navascript_root_frame_capacity == 0
                              ? 64
                              : navascript_root_frame_capacity * 2;
        if (capacity < navascript_root_frame_capacity
            || capacity > SIZE_MAX / sizeof(NavaScriptRootFrame)) {
            navascript_gc_oom();
        }
        NavaScriptRootFrame *frames = (NavaScriptRootFrame *)realloc(
            navascript_root_frames, capacity * sizeof(NavaScriptRootFrame));
        if (frames == NULL) {
            navascript_gc_oom();
        }
        navascript_root_frames = frames;
        navascript_root_frame_capacity = capacity;
    }
    navascript_root_frames[navascript_root_frame_count].cells = cells;
    navascript_root_frames[navascript_root_frame_count].count = count;
    navascript_root_frame_count += 1;
}

void navascript_gc_pop_frame(void) {
    navascript_gc_ensure_ready();
    if (navascript_root_frame_count == 0) {
        navascript_runtime_error("GC frame stack underflow");
    }
    navascript_root_frame_count -= 1;
}

void navascript_gc_add_global_root(void *cell) {
    navascript_gc_ensure_ready();
    if (cell == NULL) {
        navascript_runtime_error("GC global root: null cell");
    }
    if (navascript_global_root_count == navascript_global_root_capacity) {
        size_t capacity = navascript_global_root_capacity == 0
                              ? 16
                              : navascript_global_root_capacity * 2;
        if (capacity < navascript_global_root_capacity
            || capacity > SIZE_MAX / sizeof(void *)) {
            navascript_gc_oom();
        }
        void **roots = (void **)realloc(navascript_global_roots,
                                        capacity * sizeof(void *));
        if (roots == NULL) {
            navascript_gc_oom();
        }
        navascript_global_roots = roots;
        navascript_global_root_capacity = capacity;
    }
    navascript_global_roots[navascript_global_root_count] = cell;
    navascript_global_root_count += 1;
}

void *navascript_gc_alloc(size_t bytes, NavaScriptGcKind kind,
                          const uint8_t *pointer_flags) {
    navascript_gc_ensure_ready();
    if (bytes > SIZE_MAX - (NAVASCRIPT_ALIGNMENT - 1)) {
        navascript_runtime_error("allocation too large");
    }
    if (navascript_bytes_since_collection >= navascript_next_collection_threshold) {
        navascript_collect_internal();
    }
    size_t aligned = (bytes + (NAVASCRIPT_ALIGNMENT - 1))
                     & ~(size_t)(NAVASCRIPT_ALIGNMENT - 1);
    if (aligned == 0) {
        aligned = NAVASCRIPT_ALIGNMENT;
    }
    NavaScriptGcBlock *block = navascript_take_free(aligned);
    if (block == NULL) {
        block = navascript_carve_block(aligned);
        block->payload_size = aligned;
    }
    size_t allocated = block->payload_size;
    block->magic = NAVASCRIPT_BLOCK_MAGIC;
    block->kind = (uint32_t)kind;
    block->marked = 0;
    block->pointer_flags = pointer_flags;
    block->next = navascript_blocks;
    navascript_blocks = block;
    memset(block->payload, 0, allocated);
    if (navascript_live_total > SIZE_MAX - allocated) {
        navascript_runtime_error("allocation too large");
    }
    navascript_live_total += allocated;
    if (allocated > SIZE_MAX - navascript_bytes_since_collection) {
        navascript_bytes_since_collection = SIZE_MAX;
    } else {
        navascript_bytes_since_collection += allocated;
    }
    navascript_pointer_map_insert(&navascript_pointer_map, block->payload);
    return block->payload;
}

void *navascript_alloc(size_t bytes) {
    return navascript_gc_alloc(bytes, NAVASCRIPT_GC_RAW, NULL);
}

void navascript_runtime_error(const char *message) {
    fprintf(stderr, "navascript: runtime error: %s\n", message);
    exit(1);
}

/* Array.isArray: true only for live GC array blocks (parsed arrays are
 * boxed references and report false — a documented divergence). */
int navascript_gc_is_array(void *pointer) {
    if (pointer == NULL) {
        return 0;
    }
    if (!navascript_pointer_map_contains(&navascript_pointer_map, pointer)) {
        return 0;
    }
    NavaScriptGcBlock *block = navascript_block_from_payload(pointer);
    return block->magic == NAVASCRIPT_BLOCK_MAGIC
        && block->kind == (uint32_t)NAVASCRIPT_GC_ARRAY;
}
