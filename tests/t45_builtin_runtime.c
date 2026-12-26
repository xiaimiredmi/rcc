#include <stdio.h>

int main(void) {
    unsigned x = 0x11223344;
    short s = 0x1234;
    unsigned v = 45; /* 0b101101, 4 set bits; runtime (non-constant) operand */
    int p = __builtin_popcount(v);
    unsigned b32 = __builtin_bswap32(x);
    unsigned b16 = __builtin_bswap16(s);
    printf("%d %x %x\n", p, b32, b16);
    return 0;
}
