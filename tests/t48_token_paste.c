#include <stdio.h>

/* Function-like macro token paste on both sides. */
#define PA(a, b) a##b

/* Object-like macro body token paste. */
#define OBJ abc##def

/* Three-way chained paste a##b##c. */
#define CAT3(a, b, c) a##b##c

/* Two-level macro rescanned, then paste (X##Y). */
#define __AC(X, Y) (X##Y)
#define _AC(X, Y) __AC(X, Y)

int main(void) {
    int PA(foo, bar) = 3;
    int OBJ = 4;
    int CAT3(abc, def, ghi) = 5;
    unsigned long z = _AC(0x1234, UL);
    printf("%d %d %d %lu\n", foobar, abcdef, abcdefghi, z);
    return 0;
}
