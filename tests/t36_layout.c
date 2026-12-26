#include <stdio.h>

struct Outer {
    struct { int x; int y; };
    int z;
};
struct Flex { int n; char data[]; };

int main(void) {
    struct Outer o;
    o.x = 1; o.y = 2; o.z = 3;
    struct Flex f;
    f.n = 3;
    printf("%d %d %d %d\n", o.x, o.y, o.z, f.n);
    return 0;
}
