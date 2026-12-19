/* Math object helpers that LLVM intrinsics cannot express directly:
 * NaN-propagating max/min (JavaScript semantics) and Math.round. */
#include "navascript_runtime.h"

#include <math.h>
#include <stdlib.h>

double navascript_math_max(double left, double right) {
    if (isnan(left) || isnan(right)) {
        return NAN;
    }
    return fmax(left, right) == left ? left : right;
}

double navascript_math_min(double left, double right) {
    if (isnan(left) || isnan(right)) {
        return NAN;
    }
    return fmin(left, right) == left ? left : right;
}

double navascript_math_round(double value) {
    /* JavaScript rounds half toward positive infinity and is the identity
     * for magnitudes at or above 2^52 (where no fraction is represented). */
    if (!isfinite(value) || fabs(value) >= 4503599627370496.0) {
        return value;
    }
    return floor(value + 0.5);
}

double navascript_math_random(void) {
    return (double)arc4random() / 4294967296.0;
}
