#include <stdio.h>
#define A
#ifdef A
#define V 1
#elifdef B
#define V 2
#else
#define V 3
#endif
#ifndef C
#define W 4
#elifndef D
#define W 5
#else
#define W 6
#endif
int main(void) {
    printf("%d %d\n", V, W);
    return 0;
}
