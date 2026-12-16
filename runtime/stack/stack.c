/* Stack exhaustion guard.
 *
 * Generated code calls `navascript_stack_overflow` paths from every function
 * prologue: it compares the current stack pointer against a floor derived
 * from the process stack limit (`RLIMIT_STACK`, captured in `main` before any
 * NavaScript code runs) and diagnoses deep recursion instead of overflowing
 * into unmapped memory. The check is by stack address, not frame count, so
 * it is sound for frames of any size. Supported targets (ARM64, x86-64)
 * grow their stacks downward; the runtime is single-threaded, so one floor
 * recorded at startup covers every frame. A floor of 0 disables the check
 * (unit tests that define their own `main` never initialise it).
 */
#include "navascript_runtime.h"

#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>

static uintptr_t navascript_stack_floor_value = 0;

uintptr_t navascript_current_sp(void) {
    /* The volatile local guarantees a real stack slot; reading its address
     * back through a volatile variable yields a value a few bytes above the
     * true stack pointer — far inside the 1 MiB safety margin. */
    volatile char marker = 0;
    volatile uintptr_t sp = (uintptr_t)&marker;
    (void)marker;
    return sp;
}

void navascript_stack_limit_init(void) {
    /* Keep 1 MiB of headroom below the floor for the diagnostic path (and
     * libc frames running under generated code) to use safely. */
    const size_t margin = 1024u * 1024u;
    const size_t default_usable = 64u * 1024u * 1024u;
    struct rlimit limit;
    size_t usable = default_usable;
    if (getrlimit(RLIMIT_STACK, &limit) == 0
        && limit.rlim_cur != RLIM_INFINITY) {
        if (limit.rlim_cur > (rlim_t)margin) {
            usable = (size_t)limit.rlim_cur - margin;
        } else {
            usable = (size_t)limit.rlim_cur / 2;
        }
    }
    uintptr_t top = navascript_current_sp();
    navascript_stack_floor_value = top > usable ? top - usable : 0;
}

uintptr_t navascript_stack_floor(void) {
    return navascript_stack_floor_value;
}

void navascript_stack_overflow(void) {
    fputs("navascript: stack overflow (deep recursion?)\n", stderr);
    exit(1);
}
