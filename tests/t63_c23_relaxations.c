#include <stdio.h>

int f(int a, int) { return a; }

int g() { return 7; }

int main(void) {
    int a[3] = {};
    int x = 1;
label:
    int y = x + 2;
    printf("%d %d %d %d %d\n", a[0], a[2], y, f(3, 99), g());
    return 0;
}
