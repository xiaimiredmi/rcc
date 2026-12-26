#include <stdio.h>

int main(void) {
    int a = ({ int x = 3; int y = 4; x + y; });
    int b = ({ int z = a * 2; z + 1; });
    typeof(a) p = a;
    typeof(int) q = 9;
    __typeof__(b) r = b;
    printf("%d %d %d %d %d\n", a, b, p, q, r);
    return 0;
}
