#include <stdio.h>

#define CAT(a, b) a##b
#define XCAT(a, b) CAT(a, b)
#define NUM(a, b) a##b
#define STR(x) #x
#define JOIN3(a, b, c) a##b##c

int main(void) {
    int foobar = 7;
    int ab = 11;
    int abc = 13;

    printf("%d\n", CAT(foo, bar));
    printf("%d\n", NUM(12, 34));
    printf("%d\n", JOIN3(a, b, c));
    printf("%d\n", CAT(a, b));
    printf("%s\n", STR(paste me));
    printf("%d\n", XCAT(1, 2));
    return 0;
}
