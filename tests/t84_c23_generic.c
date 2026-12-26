#include <stdio.h>
#define TYPEOF(x) _Generic((x), int: "int", unsigned int: "unsigned", long: "long", double: "double", char *: "char*", default: "other")
int main(void) {
    int i = 1;
    unsigned int u = 2;
    long l = 3;
    double d = 4.0;
    printf("%s %s %s %s %s\n", TYPEOF(i), TYPEOF(u), TYPEOF(l), TYPEOF(d), TYPEOF("hi"));
    printf("%d\n", _Generic(i, int: 1, default: 2));
    return 0;
}
