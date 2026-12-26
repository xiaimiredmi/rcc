#include <stdio.h>

int main(void) {
    printf("%g %g %g\n", 3.14159, 1000000.0, 0.00001);
    printf("%.3g %.3g\n", 3.14159, 1000000.0);
    printf("%G %#g\n", 1000000.0, 3.0);
    printf("%.10g\n", 1.0 / 3.0);
    printf("%g %g\n", 0.0, 12345.0);
    return 0;
}
