#include <stdio.h>
#include <setjmp.h>

static jmp_buf env;
static int reached;

static void jump_out(int code)
{
    reached++;
    longjmp(env, code);
}

static int descend(int depth)
{
    if (depth == 0)
        jump_out(9);
    return descend(depth - 1) + 1;
}

int main(void)
{
    int v;
    int rounds = 0;

    v = setjmp(env);
    printf("v=%d reached=%d\n", v, reached);
    if (v == 0)
        jump_out(4);
    if (v == 4)
        descend(3);
    while (rounds < 2) {
        rounds++;
        v = setjmp(env);
        if (v == 0)
            longjmp(env, 1 + rounds * 2);
        printf("round %d v=%d\n", rounds, v);
    }
    printf("end v=%d reached=%d\n", v, reached);
    return 0;
}
