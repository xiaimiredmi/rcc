#include <stdio.h>

int popcount(long x) {
    int c = 0;
    while (x) { c += x & 1; x >>= 1; }
    return c;
}

int main(void) {
    int v = 0;
    v |= 1 << 3;
    v |= 1 << 5;
    printf("%d %d\n", v, popcount(v));
    printf("%d\n", v & ~(1 << 3));
    printf("%d %d\n", (v >> 3) & 1, (v >> 2) & 1);
    printf("%d\n", 0xff & 0x0f);
    printf("%ld\n", 1L << 40);
    int mask = 0;
    mask = mask | 0x10;
    mask = mask | 0x01;
    printf("%d\n", mask);
    printf("%d\n", popcount(0xffffffffL));
    return 0;
}
