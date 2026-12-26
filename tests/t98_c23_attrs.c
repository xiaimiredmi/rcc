#include <stddef.h>
#include <stdio.h>

[[maybe_unused]] static int unused_local = 42;

static int classify(int x) {
    switch (x) {
        case 0:
            return 10;
        case 1:
            return 20;
        default:
            unreachable();
    }
}

int main(void) {
    int y = 5;
    [[maybe_unused]] int z = y + 1;
    printf("%d %d\n", classify(0), classify(1));
    return 0;
}
