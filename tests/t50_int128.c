/* __int128 gcc-vs-rcc cross-check baseline driver.
 * Covers signed / unsigned 128-bit: add, sub, mul, div, mod, shifts, compare,
 * and prints each result as high64 + low64 hex. Deterministic fixed operands.
 */
#include <stdio.h>
#include <stdint.h>

static void pu128(const char *tag, unsigned __int128 v) {
    uint64_t hi = (uint64_t)(v >> 64);
    uint64_t lo = (uint64_t)v;
    printf("%s=0x%016llx%016llx\n", tag,
           (unsigned long long)hi, (unsigned long long)lo);
}

static void ps128(const char *tag, signed __int128 v) {
    unsigned __int128 mag = v < 0 ? (unsigned __int128)(-v) : (unsigned __int128)v;
    uint64_t hi = (uint64_t)(mag >> 64);
    uint64_t lo = (uint64_t)mag;
    printf("%s=%s0x%016llx%016llx\n", tag, v < 0 ? "-" : "+",
           (unsigned long long)hi, (unsigned long long)lo);
}

int main(void) {
    /* unsigned operands */
    unsigned __int128 ua = ((unsigned __int128)0x123456789ABCDEF0ULL << 64)
                          | 0x1122334455667788ULL;
    unsigned __int128 ub = ((unsigned __int128)0x0000000000000003ULL << 64)
                          | 0x0000000000007FFFULL;

    pu128("ua", ua);
    pu128("ub", ub);
    pu128("ua+ub", ua + ub);
    pu128("ua-ub", ua - ub);
    pu128("ua*ub", ua * ub);
    pu128("ua/ub", ua / ub);
    pu128("ua%ub", ua % ub);
    pu128("ua<<3", ua << 3);
    pu128("ua>>3", ua >> 3);
    printf("ua<ub=%d ua>ub=%d ua==ub=%d\n", ua < ub, ua > ub, ua == ub);

    /* signed operands */
    signed __int128 sa = ((signed __int128)0x0FFF000000000000ULL << 64)
                       | 0xFFFFFFFFFFFFFFFEULL;
    signed __int128 sb = -(((signed __int128)0x0000000000000002ULL << 64)
                         | 0x0000000000000011ULL);

    ps128("sa", sa);
    ps128("sb", sb);
    ps128("sa+sb", sa + sb);
    ps128("sa-sb", sa - sb);
    ps128("sa*sb", sa * sb);
    ps128("sa/sb", sa / sb);
    ps128("sa%sb", sa % sb);
    ps128("sa<<2", sa << 2);
    ps128("sa>>2", sa >> 2);
    printf("sa<sb=%d sa>sb=%d sa==sb=%d\n", sa < sb, sa > sb, sa == sb);

    /* edge: zero, one, max-ish shift of 64 */
    unsigned __int128 z = 0, o = 1;
    pu128("z*o", z * o);
    pu128("o<<64", o << 64);
    pu128("o<<120", o << 120);
    return 0;
}
