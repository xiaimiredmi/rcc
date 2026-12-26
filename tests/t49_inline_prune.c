#include <stdio.h>

/* Unreferenced static inline: its unsupported asm must be pruned and must
 * not emit a warning. */
static inline int unused_asm(void) {
    asm volatile("");
    return 1;
}

/* Called static inline: its unsupported asm stays in an emitted function and
 * the warning must still be reported at codegen time. */
static inline int called_asm(int x) {
    asm volatile("" : "+r"(x));
    return x;
}

int main(void) {
    printf("%d\n", called_asm(7));
    return 0;
}
