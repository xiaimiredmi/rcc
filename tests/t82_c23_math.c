#include <stdio.h>
#include <math.h>
int main(void) {
    printf("%.6f %.6f %.6f\n", floor(2.7), ceil(2.1), round(2.5));
    printf("%.6f %.6f\n", fmod(5.5, 2.0), trunc(-3.7));
    printf("%.6f %.6f\n", exp(1.0), log(2.718281828459045));
    printf("%.6f %.6f %.6f\n", sin(1.0), cos(1.0), tan(1.0));
    printf("%.6f %.6f\n", pow(2.0, 10.0), sqrt(2.0));
    return 0;
}
