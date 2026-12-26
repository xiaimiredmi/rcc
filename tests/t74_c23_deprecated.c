#include <stdio.h>
[[deprecated]] int old_func(void) { return 1; }
int main(void) {
    printf("%d\n", old_func());
    return 0;
}
