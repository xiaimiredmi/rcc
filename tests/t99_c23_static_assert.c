#include <stdio.h>

_Static_assert(sizeof(int) == 4, "int is 4 bytes");
static_assert(sizeof(long) >= 4, "long is at least 4 bytes");
_Static_assert(1 + 1 == 2, "arithmetic works");

int main(void) {
    printf("ok\n");
    return 0;
}
