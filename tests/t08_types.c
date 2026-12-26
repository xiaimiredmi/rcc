#include <stdio.h>

typedef int myint;
typedef struct { int a; int b; } pair;

enum color { RED, GREEN = 5, BLUE };

int main(void) {
    myint x = 10;
    pair p;
    p.a = x;
    p.b = x * 2;
    printf("%d %d %d\n", p.a, p.b, x);

    printf("%d %d %d\n", RED, GREEN, BLUE);

    printf("%d %d %d\n", sizeof(char), sizeof(int), sizeof(long));
    printf("%d %d\n", sizeof(int *), sizeof(pair));
    printf("%d\n", sizeof(x));
    printf("%d\n", sizeof x);

    char c = 200;
    printf("%d\n", c);

    int i = 3;
    char d = i;
    printf("%d\n", d);

    long l = i;
    printf("%ld\n", l);
    return 0;
}
