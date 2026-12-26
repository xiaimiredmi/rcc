#include <stdio.h>

const char *fn(void) { return __func__; }

int main(void) {
    printf("%s %s\n", __DATE__, __TIME__);
    printf("%d %d %d\n", __COUNTER__, __COUNTER__, __COUNTER__);
    printf("%s\n", fn());
    printf("%s\n", __BASE_FILE__);
    return 0;
}
