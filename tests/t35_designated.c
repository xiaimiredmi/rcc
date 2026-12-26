#include <stdio.h>

struct S { int a; int b; int c; };
struct S g1 = { .c = 3, .a = 1 };
int g2[6] = { [3] = 30, [1] = 10, [0] = 1 };
int g3[8] = { [2 ... 4] = 7 };

int main(void) {
    struct S l1 = { .b = 5, .a = 2 };
    int l2[6] = { [2] = 20, 9 };
    int l3[8] = { [1 ... 3] = 4 };
    printf("%d %d %d | %d %d %d %d | %d %d | %d %d %d\n",
        g1.a, g1.b, g1.c, g2[0], g2[1], g2[3], g2[5],
        l1.a, l1.b, l2[0], l2[2], l3[1], l3[4]);
    printf("%d %d %d\n", g3[2], g3[4], g3[5]);
    return 0;
}
