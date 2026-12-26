#define __printf(a, b)

__printf(2, 3) int add3(int x, int y);

int add3(int x, int y) {
    return x + y;
}

#include <stdio.h>

int main(void) {
    printf("%d\n", add3(2, 3));
    return 0;
}
