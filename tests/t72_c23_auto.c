#include <stdio.h>
int main(void) {
    auto x = 3.0;
    auto n = 42;
    auto s = "hi";
    printf("%d %d %d\n", (int)(x * 2), n, s[0]);
    return 0;
}
