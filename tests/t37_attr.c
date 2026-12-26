#include <stdio.h>

int __attribute__((unused)) g_a = 1;
static int __attribute__((section(".data"))) g_b = 2;

__attribute__((always_inline)) static int add(int x, int y) {
    return x + y;
}

struct Pt { int x; int y; };

int main(void) {
    struct Pt p;
    p.x = 5; p.y = 6;
    printf("%d %d %d %d\n", g_a, g_b, add(p.x, p.y), p.y);
    return 0;
}
