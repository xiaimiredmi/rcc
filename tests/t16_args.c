#include <stdio.h>

int sum8(int a, int b, int c, int d, int e, int f, int g, int h) {
    return a + b + c + d + e + f + g + h;
}

int main(void) {
    printf("%d %d %d %d %d %d %d %d\n", 1, 2, 3, 4, 5, 6, 7, 8);
    printf("%d\n", sum8(1, 2, 3, 4, 5, 6, 7, 8));
    printf("%s-%s-%s-%s-%s\n", "a", "b", "c", "d", "e");
    printf("%d %d %d %d %d %d %d %d %d %d\n", 0, 1, 2, 3, 4, 5, 6, 7, 8, 9);
    return 0;
}
