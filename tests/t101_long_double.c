/* long double: 80-bit x87 on x86-64 System V, double elsewhere.
   The extended checks are guarded so the same file also builds and passes on
   the targets where long double is a double. */
#include <stdio.h>
#include <string.h>

long double gv = 1.25L;

struct box {
    int tag;
    long double v;
};

static long double half(long double x) {
    return x / 2.0L;
}

static struct box make(int t, long double v) {
    struct box b;
    b.tag = t;
    b.v = v;
    return b;
}

int main(void) {
    long double a = 3.0L;
    long double b = half(a);
    long double c = b * b;
    long double arr[2];
    struct box bx;
    long double from_int = 7;
    int i = 9;

    arr[0] = c;
    arr[1] = arr[0] + gv;
    bx = make(5, arr[1]);

    printf("%d %d %d\n", (int)(b * 100), (int)(arr[1] * 100), bx.tag);
    printf("%d %d %d\n", (int)(c == 2.25L), (int)(c < arr[1]), (int)(-c * 4));
    printf("%d %d %d\n", (int)(bx.v * 100), (int)sizeof(long double), (int)(from_int * 2));
    printf("%d %d\n", (int)((long double)i / 4.0L * 100), (int)(from_int == 7.0L));

    arr[0] += 1.0L;
    printf("%d %d %d\n", (int)(arr[0] * 100), (int)(arr[0] > c), (int)(c != arr[0]));
    printf("%d %d\n", (int)(!arr[0]), (int)(arr[0] >= arr[1]));
    printf("%.6Lf %.6Lf\n", 1.0L / 8.0L, (long double)3 / 2);

#ifdef __x86_64__
#ifndef _WIN32
    {
        /* 1/3 rounded to 80-bit keeps a full 64-bit mantissa, which no double
           conversion can produce. */
        unsigned char raw[10];
        long double third = 1.0L / 3.0L;
        int zeros = 0;
        memcpy(raw, &third, 10);
        for (i = 1; i < 10; i++) {
            if (raw[i] == 0) zeros++;
        }
        printf("%d %d %d\n", (int)(sizeof(long double) == 16), raw[0], zeros);
    }
#endif
#endif
    return 0;
}
