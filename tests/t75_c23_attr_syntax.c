#include <stdio.h>
[[noreturn]] void stop(void) { for (;;) { } }
[[nodiscard]] int val(void) { return 5; }
int main(void) {
    int x = val();
    switch (x) {
    case 5:
        [[fallthrough]];
    default:
        printf("%d\n", x);
    }
    return 0;
}
