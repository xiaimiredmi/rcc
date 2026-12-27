#include <setjmp.h>
#include <stdio.h>

/* setjmp / longjmp: only the contexts C allows are exercised here, the
 * controlling expression of if and switch, so the resumed frame is the same
 * code a conforming program may rely on.
 */

static jmp_buf env;
static int depth_seen;

static void descend(int n) {
    depth_seen = depth_seen + 1;
    if (n == 0) {
        longjmp(env, 5);
    }
    descend(n - 1);
}

static int side_effects;

static int note(int v) {
    side_effects = side_effects + v;
    return v;
}

int main(void) {
    if (setjmp(env) == 0) {
        printf("first pass\n");
        descend(3);
        printf("never reached\n");
    } else {
        printf("resumed with depth %d\n", depth_seen);
    }

    switch (setjmp(env)) {
    case 0:
        printf("switch first\n");
        longjmp(env, 2);
        break;
    case 2:
        printf("switch value 2\n");
        break;
    default:
        printf("unexpected value\n");
        break;
    }

    jmp_buf local;
    if (setjmp(local) == 0) {
        printf("local buffer set\n");
        longjmp(local, 1);
    } else {
        printf("local buffer resumed\n");
    }

    int total = 0;
    int i = 0;
    while (i < 3) {
        total = total + note(i);
        i = i + 1;
    }
    printf("total %d side %d\n", total, side_effects);

    return 0;
}
