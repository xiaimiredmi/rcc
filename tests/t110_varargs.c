#include <stdio.h>
#include <stdarg.h>
#include <string.h>

static int sum(int n, ...)
{
    va_list ap;
    int s = 0;
    int i;
    va_start(ap, n);
    for (i = 0; i < n; i++) {
        s += va_arg(ap, int);
    }
    va_end(ap);
    return s;
}

static long long sum_ll(int n, ...)
{
    va_list ap;
    long long s = 0;
    int i;
    va_start(ap, n);
    for (i = 0; i < n; i++) {
        s += va_arg(ap, long long);
    }
    va_end(ap);
    return s;
}

static void mix(int n, ...)
{
    va_list ap;
    int i;
    va_start(ap, n);
    for (i = 0; i < n; i++) {
        if (i % 2 == 0) {
            printf("d%.2f ", va_arg(ap, double));
        } else {
            printf("i%d ", va_arg(ap, int));
        }
    }
    va_end(ap);
    printf("\n");
}

static void chars(const char *tag, ...)
{
    va_list ap;
    const char *s;
    va_start(ap, tag);
    printf("%s", tag);
    for (;;) {
        s = va_arg(ap, const char *);
        if (s == 0) {
            break;
        }
        printf(" [%s]", s);
    }
    va_end(ap);
    printf("\n");
}

int main(void)
{
    printf("sum3=%d\n", sum(3, 1, 2, 3));
    printf("sum9=%d\n", sum(9, 1, 2, 3, 4, 5, 6, 7, 8, 9));
    printf("ll=%lld\n", sum_ll(3, 1000000LL, 2000000LL, 3LL));
    mix(4, 1.5, 10, 2.25, 20);
    chars("tag", "a", "bb", "ccc", (const char *)0);
    return 0;
}
