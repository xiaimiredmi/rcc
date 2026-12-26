#include <stdio.h>
#include <stdlib.h>
int main(void) {
    char *q = (char *)aligned_alloc(8, 16);
    q[0] = 'A';
    q[15] = 'B';
    printf("%c%c\n", q[0], q[15]);
    free(q);
    char *r = (char *)aligned_alloc(8, 8);
    if (r) {
        r[0] = 'C';
        printf("%c\n", r[0]);
        free(r);
    }
    printf("ok\n");
    return 0;
}
