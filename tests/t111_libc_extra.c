#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <ctype.h>
#include <limits.h>
#include <math.h>
#include <time.h>

int main(void)
{
    int e = 0;
    double ip = 0.0;
    char buf[64];
    char tbuf[40];
    time_t t1 = 86400;
    time_t t2 = 1700000000;
    struct tm *g;
    div_t d = div(17, 5);
    ldiv_t ld = ldiv(-17, 5);

    printf("%.6f %.6f\n", hypot(3.0, 4.0), hypot(1e300, 1e300));
    printf("%.6f %.6f %.6f\n", log10(1000.0), log2(1024.0), exp2(10.0));
    printf("%.6f %.6f %.6f\n", cbrt(27.0), cbrt(-8.0), fmod(1e18, 3.0));
    printf("%.6f %.6f %.6f\n", pow(-2.0, 3.0), pow(2.0, 0.5), pow(0.0, 0.0));
    double fr = frexp(8.0, &e);
    double md = modf(3.75, &ip);
    printf("%.4f %.4f %.4f\n", fr, md, ip);
    printf("%d %.4f %.4f\n", e, fmax(2.5, 1.5), fmin(2.5, 1.5));
    printf("%.1f %.1f %.1f\n", fdim(5.0, 3.0), copysign(2.0, -0.0), rint(-2.5));
    printf("%.1f %.1f %.1f\n", ldexp(1.0, 10), scalbn(3.0, 4), trunc(-3.7));
    printf("%d %d %d %d\n", isnan(NAN), isinf(INFINITY), isfinite(1.0), signbit(-0.0));
    printf("%d %d\n", fpclassify(NAN), fpclassify(1.0));
    printf("%d %d %d %d\n", (int)HUGE_VAL > 0, LLONG_MAX > 0, LLONG_MIN < 0, (long long)ULLONG_MAX < 0);
    printf("%lu %lu %s %s\n", strspn("aabbcc", "ab"), strcspn("aabbcc", "c"), strpbrk("aabbcc", "b"), strpbrk("abc", "z") ? "x" : "null");
    printf("%d %d %d %d\n", isxdigit('f'), isblank(' '), iscntrl(1), isgraph('!'));
    printf("%d %d %lld %lld\n", d.quot, d.rem, ld.quot, ld.rem);
    printf("%lld %lld %lld\n", llabs(-9LL), atoll("-42"), (long long)atoll("7"));
    printf("%.3f %.3f\n", strtof("1.25", 0), (double)strtold("2.5", 0));
    g = gmtime(&t2);
    printf("%d-%d-%d %d:%d:%d w=%d y=%d\n", g->tm_year + 1900, g->tm_mon + 1, g->tm_mday,
           g->tm_hour, g->tm_min, g->tm_sec, g->tm_wday, g->tm_yday);
    strftime(buf, 64, "%Y-%m-%d %H:%M:%S %a %b %j", g);
    printf("%s\n", buf);
    strftime(tbuf, 40, "%Y/%m/%d", gmtime(&t1));
    printf("%s %lld\n", tbuf, (long long)mktime(g));
    printf("%.0f\n", difftime(t2, t1));
    return 0;
}
