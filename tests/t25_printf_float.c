#include <stdio.h>

int main(void) {
    double a = 3.14159;
    double b = 0.5;
    printf("%f\n", a);
    printf("%.2f\n", a);
    printf("%.0f %.1f %.3f\n", 2.5, 2.25, 1.0 / 3.0);
    printf("[%8.2f][%-8.2f]\n", a, b);
    printf("%.2f %.2f\n", -7.125, 1234.5678);
    printf("%f %d %f\n", 1.5, 42, b + b);
    printf("%.4f\n", 0.00006);
    return 0;
}
