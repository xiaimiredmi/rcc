/* Thread-local storage: one copy per thread, initialised before main runs,
 * zero when no initialiser is given, and reachable through its address.
 * Single-threaded here, so the observable behaviour must match an ordinary
 * variable; t105 checks that threads really get separate copies. */
#include <stdio.h>

_Thread_local int ga = 5;
_Thread_local char gs[8] = "abc";
static _Thread_local long gz;

static long bump(void) {
    static _Thread_local int n;
    n += 3;
    return n;
}

int main(void) {
    printf("%d %s %ld\n", ga, gs, gz);
    ga = 11;
    gz = -7;
    gs[0] = 'x';
    printf("%d %s %ld\n", ga, gs, gz);

    long a = bump();
    long b = bump();
    long c = bump();
    printf("%ld %ld %ld\n", a, b, c);

    /* the objects must all have distinct addresses */
    printf("%d %d %d\n", (void *)&ga != (void *)gs, (void *)&ga != (void *)&gz,
           (void *)gs != (void *)&gz);
    printf("%d\n", (int)((char *)&gs[1] - (char *)&gs[0]));
    return 0;
}
