#include <stdio.h>

struct inner { int x; char y; };
struct outer { char a; struct inner b; };

int main(void) {
    int ai = __alignof__(int);
    int ac = _Alignof(char);
    int ad = _Alignof(double);
    int pc = __builtin_popcount(45);          /* 45 = 0b101101, 4 set bits */
    int b16 = __builtin_bswap16(0x1234);     /* 0x3412 */
    unsigned long b32 = __builtin_bswap32(0x11223344UL);
    unsigned long off = __builtin_offsetof(struct outer, b.x);
    printf("%d %d %d %d %d %lu %lu\n", ai, ac, ad, pc, b16, b32, off);
    return 0;
}
