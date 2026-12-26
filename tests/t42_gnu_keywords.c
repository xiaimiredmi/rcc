#include <stdio.h>

__extension__ typedef __const__ int c_i;

static __inline__ __const__ int f(int *p) {
    return *p + 1;
}

int main(void) {
    int x = 41;
    c_i y = 2;
    printf("%d %d\n", f(&x), y);
    return 0;
}
