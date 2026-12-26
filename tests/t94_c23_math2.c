#include <stdio.h>
#include <math.h>

int main(void) {
    printf("%.6f %.6f %.6f\n", asin(0.5), acos(0.5), atan(1.0));
    printf("%.6f %.6f\n", atan2(1.0, 1.0), atan2(-1.0, -1.0));
    printf("%.6f %.6f %.6f\n", sinh(1.0), cosh(1.0), tanh(1.0));
    return 0;
}
