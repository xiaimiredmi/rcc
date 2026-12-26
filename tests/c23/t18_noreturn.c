#include <stdio.h>
#include <stdlib.h>

[[noreturn]] void die(void) {
    for (;;) { }
}

int f(void) {
    die();
}

int main(void) {
    printf("%d\n", f());
    return 0;
}
