#include <stdio.h>
#include "util.h"

int main(void) {
    printf("%d %d\n", square(7), cube(3));
    printf("calls=%d\n", g_calls);
    return 0;
}
