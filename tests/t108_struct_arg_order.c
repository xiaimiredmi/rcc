#include <stdio.h>
#include <string.h>

struct point {
    int x;
    int y;
};

struct big {
    char tag[40];
    int n;
};

static int area(struct point p, int k)
{
    return (p.x * p.y) * k;
}

static int after_arg(int k, struct point p)
{
    return k + p.x * p.y;
}

static int around_large(int k, struct big b, int m)
{
    return k + b.n + m;
}

static int mutate(struct point p)
{
    p.x = 99;
    return p.x;
}

int main(void)
{
    struct point q;
    struct big b;

    q.x = 6;
    q.y = 7;
    memset(&b, 0, sizeof b);
    b.n = 11;

    printf("a=%d b=%d c=%d d=%d e=%d\n",
           area(q, 1), after_arg(2, q), around_large(3, b, 4), mutate(q), q.x);
    printf("keep=%d\n", q.x * q.y);
    return 0;
}
