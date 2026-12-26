#include <stdio.h>

static int sq(int x) {
    return x * x;
}

int main(void) {
    printf("%d\n", sq(6));
    return 0;
}
