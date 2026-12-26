#include <stdio.h>
int main(void) {
    double d = 1.0 / 3.0;
    printf("%.10f\n", d);
    printf("%.10g\n", d);
    long long r = (long long)(d * 10000000000.0 + 0.5);
    printf("%lld\n", r);
    printf("%lld %lld\n", r / 10000000000LL, r % 10000000000LL);
    return 0;
}
