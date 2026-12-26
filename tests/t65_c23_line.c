#include <stdio.h>

#line 500 "virt.c"
int a = __LINE__;

int main(void) {
    printf("%d %d %s\n", a, __LINE__, __FILE__);
    return 0;
}
