#include <stdio.h>
#include <stdlib.h>
int main(void) {
    char *q = (char *)aligned_alloc(8, 16);
    q[0] = 'Z';
    free_sized(q, 16);
    char *r = (char *)aligned_alloc(8, 8);
    if (r) {
        r[0] = 'Y';
        printf("%c\n", r[0]);
        free_aligned_sized(r, 8, 8);
    }
    printf("done\n");
    return 0;
}
