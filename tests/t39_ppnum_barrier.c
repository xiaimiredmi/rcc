#include <stdio.h>

/* pp-number: 1s is a valid pp-number at translation phase 3, so macro definitions
   and token pasting must accept it and not report an invalid suffix. */
#define SYNC_LEVEL_1() 1s
#define CAT(a, b) a##b
#define PASTE_SYNC() CAT(1, s)

/* Kernel builtins are undefined for the reference compiler, so provide local
   stubs; rcc lowers __memory_barrier() to a compiler barrier that emits no code. */
static void __memory_barrier(void) {}

static void barrier(void) {
    __memory_barrier();
}

int main(void) {
    barrier();
    int a = 123;
    unsigned long b = 456UL;
    printf("%d %lu\n", a, b);
    return 0;
}
