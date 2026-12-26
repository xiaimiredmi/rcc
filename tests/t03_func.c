#include <stdio.h>

int fib(int n) {
    if (n < 2) return n;
    return fib(n - 1) + fib(n - 2);
}

static int fact(int n) { return n <= 1 ? 1 : n * fact(n - 1); }

int sum6(int a, int b, int c, int d, int e, int f) {
    return a + b + c + d + e + f;
}

void print_ok(int flag) {
    if (!flag) return;
    printf("ok\n");
}

int main(void) {
    printf("%d %d\n", fib(15), fact(10));
    printf("%d\n", sum6(1, 2, 3, 4, 5, 6));
    print_ok(1);
    print_ok(0);
    return 0;
}
