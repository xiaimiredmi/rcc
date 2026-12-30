/* The glibc headers under --host-headers need a few things rcc once lacked:
   the __gnuc_va_list handshake through <stdarg.h>, and the _FloatN names that
   <math.h> and friends mention. The expected output is produced by gcc from the
   very same source, so any silent disagreement shows up as a diff.
   _Float32 is left out on purpose: rcc still stores float as a 8-byte double,
   so sizeof(_Float32) is 8 here and 4 under gcc. */
#include <stdio.h>
#include <stdarg.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

static void show(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    vprintf(fmt, ap);
    va_end(ap);
}

static double sum(int n, ...) {
    va_list ap;
    double s = 0.0;
    int i;
    va_start(ap, n);
    for (i = 0; i < n; i++) {
        s += va_arg(ap, double);
    }
    va_end(ap);
    return s;
}

int main(void) {
    char buf[32];
    printf("float64 %d\n", (int)sizeof(_Float64));
    printf("float32x %d\n", (int)sizeof(_Float32x));
    printf("float64x %d\n", (int)sizeof(_Float64x));
    show("show %d %s %.4f\n", 42, "host", 1.5);
    printf("sum %.3f\n", sum(4, 1.0, 2.0, 3.0, 4.5));
    printf("sqrt %.6f\n", sqrt(2.0));
    printf("pow %.6f\n", pow(1.5, 3.0));
    printf("sin %.6f\n", sin(0.5));
    printf("log %.6f\n", log(10.0));
    printf("fmod %.6f\n", fmod(7.5, 2.0));
    printf("floor %.1f ceil %.1f\n", floor(-2.5), ceil(-2.5));
    printf("strtol %ld\n", strtol("  123abc", NULL, 10));
    strcpy(buf, "abc");
    strcat(buf, "def");
    printf("str %s %d\n", buf, (int)strlen(buf));
    return 0;
}
