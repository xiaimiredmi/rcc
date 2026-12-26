#ifndef _RCC_STDCKDINT_H
#define _RCC_STDCKDINT_H

/* Checked integer arithmetic (C23). Type-generic macros dispatch on the
 * result pointer's pointee type; overflow returns 1 and stores the wrapped
 * result. Supported pointee types: int, unsigned int, long, unsigned long
 * (rcc's long is 64-bit). Other types fall through to an undefined symbol,
 * which fails the link instead of silently miscomputing.
 */
int __rcc_ckd_unsupported_type(void);

static int __ckd_add_u(unsigned int *r, unsigned int a, unsigned int b) {
    unsigned int s = a + b;
    *r = s;
    return s < a;
}
static int __ckd_add_i(int *r, int a, int b) {
    unsigned int s = (unsigned int)a + (unsigned int)b;
    int res = (int)s;
    *r = res;
    return (b > 0 && res < a) || (b < 0 && res > a);
}
static int __ckd_add_ul(unsigned long *r, unsigned long a, unsigned long b) {
    unsigned long s = a + b;
    *r = s;
    return s < a;
}
static int __ckd_add_l(long *r, long a, long b) {
    unsigned long s = (unsigned long)a + (unsigned long)b;
    long res = (long)s;
    *r = res;
    return (b > 0 && res < a) || (b < 0 && res > a);
}

static int __ckd_sub_u(unsigned int *r, unsigned int a, unsigned int b) {
    unsigned int s = a - b;
    *r = s;
    return a < b;
}
static int __ckd_sub_i(int *r, int a, int b) {
    unsigned int s = (unsigned int)a - (unsigned int)b;
    int res = (int)s;
    *r = res;
    return (b < 0 && res < a) || (b > 0 && res > a);
}
static int __ckd_sub_ul(unsigned long *r, unsigned long a, unsigned long b) {
    unsigned long s = a - b;
    *r = s;
    return a < b;
}
static int __ckd_sub_l(long *r, long a, long b) {
    unsigned long s = (unsigned long)a - (unsigned long)b;
    long res = (long)s;
    *r = res;
    return (b < 0 && res < a) || (b > 0 && res > a);
}

static int __ckd_mul_u(unsigned int *r, unsigned int a, unsigned int b) {
    unsigned long p = (unsigned long)a * (unsigned long)b;
    *r = (unsigned int)p;
    return p > 4294967295UL;
}
static int __ckd_mul_i(int *r, int a, int b) {
    long p = (long)a * (long)b;
    *r = (int)p;
    return p > 2147483647L || p < -2147483647L - 1L;
}
static int __ckd_mul_ul(unsigned long *r, unsigned long a, unsigned long b) {
    unsigned long p = a * b;
    *r = p;
    if (a == 0 || b == 0) return 0;
    return p / a != b;
}
static int __ckd_mul_l(long *r, long a, long b) {
    long p = a * b;
    *r = p;
    if (a == 0 || b == 0) return 0;
    if (a == -1 && b == -9223372036854775807L - 1L) return 1;
    if (b == -1 && a == -9223372036854775807L - 1L) return 1;
    return p / a != b;
}

#define ckd_add(result, a, b) \
  __builtin_choose_expr(__builtin_types_compatible_p(typeof(*(result)), unsigned int), \
    __ckd_add_u((unsigned int *)(result), (unsigned int)(a), (unsigned int)(b)), \
  __builtin_choose_expr(__builtin_types_compatible_p(typeof(*(result)), int), \
    __ckd_add_i((int *)(result), (int)(a), (int)(b)), \
  __builtin_choose_expr(__builtin_types_compatible_p(typeof(*(result)), unsigned long), \
    __ckd_add_ul((unsigned long *)(result), (unsigned long)(a), (unsigned long)(b)), \
  __builtin_choose_expr(__builtin_types_compatible_p(typeof(*(result)), long), \
    __ckd_add_l((long *)(result), (long)(a), (long)(b)), \
    __rcc_ckd_unsupported_type()))))

#define ckd_sub(result, a, b) \
  __builtin_choose_expr(__builtin_types_compatible_p(typeof(*(result)), unsigned int), \
    __ckd_sub_u((unsigned int *)(result), (unsigned int)(a), (unsigned int)(b)), \
  __builtin_choose_expr(__builtin_types_compatible_p(typeof(*(result)), int), \
    __ckd_sub_i((int *)(result), (int)(a), (int)(b)), \
  __builtin_choose_expr(__builtin_types_compatible_p(typeof(*(result)), unsigned long), \
    __ckd_sub_ul((unsigned long *)(result), (unsigned long)(a), (unsigned long)(b)), \
  __builtin_choose_expr(__builtin_types_compatible_p(typeof(*(result)), long), \
    __ckd_sub_l((long *)(result), (long)(a), (long)(b)), \
    __rcc_ckd_unsupported_type()))))

#define ckd_mul(result, a, b) \
  __builtin_choose_expr(__builtin_types_compatible_p(typeof(*(result)), unsigned int), \
    __ckd_mul_u((unsigned int *)(result), (unsigned int)(a), (unsigned int)(b)), \
  __builtin_choose_expr(__builtin_types_compatible_p(typeof(*(result)), int), \
    __ckd_mul_i((int *)(result), (int)(a), (int)(b)), \
  __builtin_choose_expr(__builtin_types_compatible_p(typeof(*(result)), unsigned long), \
    __ckd_mul_ul((unsigned long *)(result), (unsigned long)(a), (unsigned long)(b)), \
  __builtin_choose_expr(__builtin_types_compatible_p(typeof(*(result)), long), \
    __ckd_mul_l((long *)(result), (long)(a), (long)(b)), \
    __rcc_ckd_unsupported_type()))))

#endif
