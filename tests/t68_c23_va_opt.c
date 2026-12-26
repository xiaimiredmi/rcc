#include <stdio.h>

#define P(fmt, ...) printf(fmt __VA_OPT__(,) __VA_ARGS__)
#define SUM(a, ...) (a __VA_OPT__(+ __VA_ARGS__))

int main(void) {
    P("%d\n", 42);
    P("%d %d\n", 1, 2);
    P("done\n");
    printf("%d %d\n", SUM(5), SUM(5, 6));
    return 0;
}
