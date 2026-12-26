#include <stdio.h>

int g(void) { return 7; }
int h() { return 8; }
int f(int a, int b) { return a + b; }

int main(void) {
    printf("%d %d %d\n", g(), h(), f(3, 4));
    return 0;
}
