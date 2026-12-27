#include <stdio.h>
int main(void) {
    _BitInt(7) a = 100;
    _BitInt(7) b = 50;
    _BitInt(7) c = a + b;
    printf("%d %d %d\n", (int)a, (int)b, (int)c);
    return 0;
}
