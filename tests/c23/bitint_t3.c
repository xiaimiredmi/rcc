#include <stdio.h>

struct S {
    char c;
    _BitInt(7) b;
    _BitInt(33) w;
};

union U {
    _BitInt(7) a;
    char c;
};

static _BitInt(7) g7 = 100;
static unsigned _BitInt(4) gu4 = 15;
static _BitInt(33) gw = 4294967290;

static _BitInt(7) add7(_BitInt(7) x, _BitInt(7) y)
{
    return x + y;
}

static _BitInt(7) retwrap(void)
{
    return 100 + 100;
}

int main(void)
{
    _BitInt(7) a = 100, b = 50;
    _BitInt(7) c;
    unsigned _BitInt(4) u = 15;
    _BitInt(64) big = 9223372036854775807LL;
    struct S s;
    union U un;
    _BitInt(7) arr[4];
    int i, sum = 0;

    c = a + b;
    printf("add %d %d\n", (int)a, (int)c);
    printf("sub %d\n", (int)(a - 60));
    printf("mul %d\n", (int)(a * 2));
    printf("div %d\n", (int)(a / 3));
    printf("mod %d\n", (int)(a % 3));
    c = -100;
    printf("neg %d\n", (int)c);
    printf("shl %d\n", (int)((_BitInt(7))1 << 6));
    printf("shr %d\n", (int)((_BitInt(7))-64 >> 2));
    printf("cmp %d %d\n", a > b, (int)(-1) < 0);

    u = (unsigned _BitInt(4))15 + (unsigned _BitInt(4))1;
    printf("u4 wrap %u\n", (unsigned)u);
    printf("big %lld %lld\n", (long long)big, (long long)(big + 1));

    printf("global %d %u %lld\n", (int)g7, (unsigned)gu4, (long long)gw);

    s.c = 'x';
    s.b = 100;
    s.w = 4294967290;
    printf("struct %d %d %lld\n", (int)sizeof(struct S), (int)s.b, (long long)s.w);

    un.a = (_BitInt(7))100;
    printf("union %d %d\n", (int)sizeof(union U), (int)un.a);

    for (i = 0; i < 4; i++) arr[i] = (_BitInt(7))(i * 50);
    for (i = 0; i < 4; i++) sum += (int)arr[i];
    printf("array %d %d\n", (int)arr[2], sum);

    printf("call %d %d\n", (int)add7(100, 50), (int)add7(-1, -1));
    printf("retwrap %d\n", (int)retwrap());

    return 0;
}
