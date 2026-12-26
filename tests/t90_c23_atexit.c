#include <stdio.h>
#include <stdlib.h>

static void f1(void) { printf("f1\n"); }
static void f2(void) { printf("f2\n"); }
static void f3(void) { printf("f3\n"); }

int main(void) {
    atexit(f1);
    atexit(f2);
    atexit(f3);
    printf("main\n");
    return 0;
}
