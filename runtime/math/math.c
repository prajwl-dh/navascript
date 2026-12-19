/* Math object helpers that direct instructions cannot express directly:
 * NaN-propagating max/min and Math.round. */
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
    /* Rounding is half toward positive infinity and is the identity
     * for magnitudes at or above 2^52 (where no fraction is represented). */
    if (!isfinite(value) || fabs(value) >= 4503599627370496.0) {
        return value;
    }
    return floor(value + 0.5);
}

double navascript_math_random(void) {
    return (double)arc4random() / 4294967296.0;
}

double navascript_math_abs(double value) {
    return fabs(value);
}

double navascript_math_floor(double value) {
    return floor(value);
}

double navascript_math_ceil(double value) {
    return ceil(value);
}

double navascript_math_sqrt(double value) {
    return sqrt(value);
}

double navascript_math_pow(double base, double exponent) {
    return pow(base, exponent);
}
