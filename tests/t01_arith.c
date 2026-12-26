#include <stdio.h>

int main(void) {
    int a = 17, b = 5;
    printf("%d %d %d %d %d\n", a + b, a - b, a * b, a / b, a % b);
    printf("%d\n", 2 + 3 * 4 - 6 / 2);
    printf("%d\n", (2 + 3) * (4 - 1));
    printf("%d %d %d\n", a & b, a | b, a ^ b);
    printf("%d %d\n", a << 2, a >> 1);
    printf("%d %d %d\n", -a, ~a, !a);
    printf("%d %d %d\n", a < b, a == b, a >= b);
    printf("%d\n", 1 && 0 || 1);
    printf("%d\n", 0 ? 111 : 222);
    long big = 1000000L * 3;
    printf("%ld\n", big);
    printf("%d\n", 7 / -2);
    printf("%d\n", -7 % 3);
    return 0;
}
