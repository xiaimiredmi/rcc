#include <stdio.h>
int main(void) {
    printf("%+d\n", 42);
    printf("%+d\n", -42);
    printf("%#x\n", 42);
    printf("%#X\n", 42);
    printf("%#o\n", 42);
    printf("%e\n", 1.0 / 3.0);
    printf("%.2e\n", 12345.6789);
    printf("%e\n", 0.0);
    return 0;
}
