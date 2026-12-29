#ifndef _RCC_MATH_H
#define _RCC_MATH_H

double sqrt(double x);
double fabs(double x);
double floor(double x);
double ceil(double x);
double trunc(double x);
double round(double x);
double rint(double x);
double nearbyint(double x);
double fmod(double x, double y);
double remainder(double x, double y);
double pow(double x, double y);
double exp(double x);
double exp2(double x);
double log(double x);
double log10(double x);
double log2(double x);
double ldexp(double x, int n);
double scalbn(double x, int n);
double scalbln(double x, long n);
double frexp(double x, int *e);
double modf(double x, double *ip);
double hypot(double x, double y);
double cbrt(double x);
double fmax(double x, double y);
double fmin(double x, double y);
double fdim(double x, double y);
double copysign(double x, double y);
double nextafter(double x, double y);
double nan(char *tag);
double sin(double x);
double cos(double x);
double tan(double x);
double asin(double x);
double acos(double x);
double atan(double x);
double atan2(double y, double x);
double sinh(double x);
double cosh(double x);
double tanh(double x);

double __rcc_nan_value(void);
double __rcc_inf_value(void);
int __rcc_isnan(double x);
int __rcc_isinf(double x);
int __rcc_signbit(double x);
int __rcc_fpclassify(double x);

#define NAN (1.7976931348623157e308 * 10.0 - 1.7976931348623157e308 * 10.0)
#define INFINITY (1.7976931348623157e308 * 10.0)
#define HUGE_VAL (1.7976931348623157e308 * 10.0)
#define HUGE_VALF ((float)(1.7976931348623157e308 * 10.0))
#define HUGE_VALL ((long double)(1.7976931348623157e308 * 10.0))

#define FP_NAN 0
#define FP_INFINITE 1
#define FP_ZERO 2
#define FP_SUBNORMAL 3
#define FP_NORMAL 4

/* The classification macros are plain C expressions rather than calls into the
 * rcc runtime, so a program that uses this header also compiles with gcc and
 * clang. */
static int __rcc_math_isnan(double x) { return x != x; }
static int __rcc_math_isinf(double x) {
    return x > 1.7976931348623157e308 || x < -1.7976931348623157e308;
}
static int __rcc_math_signbit(double x) {
    if (x < 0.0) return 1;
    if (x == 0.0) return 1.0 / x < 0.0;
    return 0;
}
static int __rcc_math_fpclassify(double x) {
    if (x != x) return FP_NAN;
    if (x > 1.7976931348623157e308 || x < -1.7976931348623157e308) return FP_INFINITE;
    if (x == 0.0) return FP_ZERO;
    if (x < 2.2250738585072014e-308 && x > -2.2250738585072014e-308) return FP_SUBNORMAL;
    return FP_NORMAL;
}

#define isnan(x) (__rcc_math_isnan((double)(x)))
#define isinf(x) (__rcc_math_isinf((double)(x)))
#define isfinite(x) (!__rcc_math_isnan((double)(x)) && !__rcc_math_isinf((double)(x)))
#define signbit(x) (__rcc_math_signbit((double)(x)))
#define fpclassify(x) (__rcc_math_fpclassify((double)(x)))

#define M_PI 3.14159265358979323846
#define M_E 2.7182818284590452354
#define M_LN2 0.69314718055994530942
#define M_LN10 2.30258509299404568402
#define M_LOG2E 1.44269504088896340736
#define M_SQRT2 1.41421356237309504880

#endif