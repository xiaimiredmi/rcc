#include <stdio.h>
int main(void) {
    _BitInt(7) a = 100;   // 100 mod 128 = 100
    _BitInt(7) b = 50;    // 50
    _BitInt(7) c = a + b; // 150 mod 128 = 22
    printf("sizeof7=%zu a=%d b=%d c=%d\n", sizeof(a), (int)a, (int)b, (int)c);
    _BitInt(33) x = 4294967296LL;  // 2^32, fits 33 bits
    _BitInt(33) y = x + 1;
    printf("sizeof33=%zu x=%lld y=%lld\n", sizeof(x), (long long)x, (long long)y);
    unsigned _BitInt(7) u = 200;  // 200 mod 128 = 72
    printf("sizeofu7=%zu u=%u\n", sizeof(u), (unsigned)u);
    return 0;
}
