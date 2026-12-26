#include <stdio.h>

[[nodiscard]] static int compute(void) {
    return 42;
}

int main(void) {
    int x = compute();
    compute();
    printf("%d\n", x);
    return 0;
}
