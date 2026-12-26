#ifndef _RCC_STDBIT_H
#define _RCC_STDBIT_H

/* C23 <stdbit.h>.
 * The plain names operate on unsigned int; the _ul / _ull variants cover
 * unsigned long / unsigned long long. Bit positions are 1-based as in C23.
 * (A _Generic-based generic macro is not used here; the sized suffixes are
 * provided instead.)
 */

static inline int stdc_leading_zeros(unsigned x) {
    int z = 0;
    unsigned m = (unsigned)1 << 31;
    while (m != 0 && (x & m) == 0) { z = z + 1; m = m >> 1; }
    return z;
}

static inline int stdc_leading_ones(unsigned x) {
    return stdc_leading_zeros(~x);
}

static inline int stdc_trailing_zeros(unsigned x) {
    int z = 0;
    if (x == 0) return 32;
    while ((x & 1) == 0) { z = z + 1; x = x >> 1; }
    return z;
}

static inline int stdc_trailing_ones(unsigned x) {
    return stdc_trailing_zeros(~x);
}

static inline int stdc_count_ones(unsigned x) {
    int n = 0;
    while (x != 0) { n = n + (int)(x & 1); x = x >> 1; }
    return n;
}

static inline int stdc_count_zeros(unsigned x) {
    return 32 - stdc_count_ones(x);
}

static inline int stdc_first_leading_zero(unsigned x) {
    if (x == ~(unsigned)0) return 0;
    return stdc_leading_zeros(x) + 1;
}

static inline int stdc_first_leading_one(unsigned x) {
    if (x == 0) return 0;
    return stdc_leading_zeros(x) + 1;
}

static inline int stdc_first_trailing_zero(unsigned x) {
    if (x == ~(unsigned)0) return 0;
    return stdc_trailing_zeros(x) + 1;
}

static inline int stdc_first_trailing_one(unsigned x) {
    if (x == 0) return 0;
    return stdc_trailing_zeros(x) + 1;
}

static inline int stdc_bit_width(unsigned x) {
    if (x == 0) return 0;
    return 32 - stdc_leading_zeros(x);
}

static inline unsigned stdc_bit_floor(unsigned x) {
    if (x == 0) return 0;
    unsigned r = (unsigned)1 << (stdc_bit_width(x) - 1);
    return r;
}

static inline unsigned stdc_bit_ceil(unsigned x) {
    if (x == 0) return 0;
    unsigned p = (unsigned)1 << (stdc_bit_width(x) - 1);
    if (p == x) return p;
    return p << 1;
}

static inline int stdc_has_single_bit(unsigned x) {
    return (x != 0) && ((x & (x - 1)) == 0);
}

/* ---- unsigned long variants (width 32 or 64 per target) ---- */

static inline int stdc_leading_zeros_ul(unsigned long x) {
    int z = 0;
    unsigned long m = (unsigned long)1 << (sizeof(unsigned long) * 8 - 1);
    while (m != 0 && (x & m) == 0) { z = z + 1; m = m >> 1; }
    return z;
}

static inline int stdc_count_ones_ul(unsigned long x) {
    int n = 0;
    while (x != 0) { n = n + (int)(x & 1); x = x >> 1; }
    return n;
}

static inline int stdc_bit_width_ul(unsigned long x) {
    if (x == 0) return 0;
    return (int)(sizeof(unsigned long) * 8) - stdc_leading_zeros_ul(x);
}

static inline int stdc_has_single_bit_ul(unsigned long x) {
    return (x != 0) && ((x & (x - 1)) == 0);
}

/* ---- unsigned long long variants ---- */

static inline int stdc_count_ones_ull(unsigned long long x) {
    int n = 0;
    while (x != 0) { n = n + (int)(x & 1); x = x >> 1; }
    return n;
}

static inline int stdc_bit_width_ull(unsigned long long x) {
    if (x == 0) return 0;
    int z = 0;
    unsigned long long m = (unsigned long long)1 << 63;
    while (m != 0 && (x & m) == 0) { z = z + 1; m = m >> 1; }
    return 64 - z;
}

static inline int stdc_has_single_bit_ull(unsigned long long x) {
    return (x != 0) && ((x & (x - 1)) == 0);
}

#endif
