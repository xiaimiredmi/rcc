#include <stdio.h>

int add(int a, int b) { return a + b; }
int sub(int a, int b) { return a - b; }
int mul(int a, int b) { return a * b; }
int twice(int x) { return x * 2; }

int apply(int (*f)(int, int), int a, int b) { return f(a, b); }

int (*pick(int which))(int, int) {
    if (which == 0) return add;
    if (which == 1) return sub;
    return mul;
}

int main(void) {
    int (*fp)(int, int) = add;
    printf("%d\n", fp(3, 4));
    fp = &mul;
    printf("%d\n", fp(3, 4));
    printf("%d\n", (*fp)(6, 7));
    printf("%d\n", apply(sub, 10, 3));
    printf("%d\n", apply(twice, 21, 0));

    int (*tab[3])(int, int);
    tab[0] = add;
    tab[1] = sub;
    tab[2] = mul;
    printf("%d %d %d\n", tab[0](2, 3), tab[1](2, 3), tab[2](2, 3));

    int i;
    for (i = 0; i < 3; i++) {
        int (*g)(int, int) = pick(i);
        printf("%d ", g(8, 2));
    }
    printf("\n");
    printf("%d\n", fp == mul);
    printf("%d\n", fp != add);
    return 0;
}
