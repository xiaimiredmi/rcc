#include <stdio.h>

/* Real kernel inline asm forms from arch/x86/include/asm/bitops.h:
 *   #17 __ffs  : rep; bsf %1,%0  ("=r" / "rm")
 *   #18 ffz    : rep; bsf %1,%0  ("=r" / "r")
 *   #19 __fls  : bsr %1,%0       ("=r" / "rm")
 */
static inline unsigned long __ffs_rcc(unsigned long word) {
    unsigned long r;
    asm("rep; bsf %1,%0" : "=r"(r) : "rm"(word));
    return r;
}

static inline unsigned long ffz_rcc(unsigned long word) {
    unsigned long r;
    asm("rep; bsf %1,%0" : "=r"(r) : "r"(~word));
    return r;
}

static inline unsigned long __fls_rcc(unsigned long word) {
    unsigned long r;
    asm("bsr %1,%0" : "=r"(r) : "rm"(word));
    return r;
}

int main(void) {
    unsigned long a = 1UL << 5;
    unsigned long b = 1UL << 63;
    unsigned long c = 0xff00UL;
    unsigned long d = 0xffUL;

    printf("%lu %lu %lu\n", __ffs_rcc(a), __ffs_rcc(b), __ffs_rcc(c));
    printf("%lu %lu\n", ffz_rcc(0UL), ffz_rcc(~d));
    printf("%lu %lu %lu\n", __fls_rcc(a), __fls_rcc(c), __fls_rcc(b));
    return 0;
}
