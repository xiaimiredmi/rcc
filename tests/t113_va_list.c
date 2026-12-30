/* va_list round trips: forwarding to vprintf, va_copy, vsnprintf, and a
   variadic function that walks both integer and double arguments. glibc's
   <stdio.h> asks <stdarg.h> for the __gnuc_va_list type through the
   __need___va_list protocol, so this test would break if that handshake or the
   include guard changed. */
#include <stdio.h>
#include <stdarg.h>
#include <string.h>

static void relay(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    vprintf(fmt, ap);
    va_end(ap);
}

static int format(char *buf, size_t n, const char *fmt, ...) {
    va_list ap;
    int r;
    va_start(ap, fmt);
    r = vsnprintf(buf, n, fmt, ap);
    va_end(ap);
    return r;
}

static double mix(int n, ...) {
    va_list ap, copy;
    double sum = 0.0;
    int i;
    va_start(ap, n);
    va_copy(copy, ap);
    for (i = 0; i < n; i++) {
        sum += va_arg(ap, double) * (i + 1);
    }
    /* the copy must still see the first argument */
    printf("copy first %.2f\n", va_arg(copy, double));
    va_end(copy);
    va_end(ap);
    return sum;
}

static void twice(const char *fmt, ...) {
    va_list a, b;
    va_start(a, fmt);
    va_copy(b, a);
    vprintf(fmt, a);
    vprintf(fmt, b);
    va_end(a);
    va_end(b);
}

int main(void) {
    char buf[64];
    relay("relay %d %s %.2f\n", 7, "seven", 0.5);
    printf("formatted %d\n", format(buf, sizeof buf, "%s-%d-%.3f", "v", 9, 2.25));
    printf("buffer %s\n", buf);
    printf("mix %.2f\n", mix(3, 1.5, 2.0, 2.5));
    twice("twice %d\n", 11);
    return 0;
}
