/* Short-circuit operands must keep their calls reachable.
 * Regression: `&&` / `||` are their own AST nodes (LogAnd / LogOr), not Bin,
 * so the reachability pass used to drop any function that only appeared on
 * the right-hand side of a short-circuit operator. The call survived, the
 * body did not, and the link failed with "undefined symbol".
 */
#include <stdio.h>

static int helper(int x) { return x + 1; }

static int side(int x) { return x * 2; }

int main(void)
{
    int a = 1;
    int b = 2;
    int c = 0;
    int t = 0;

    if (a == 1 && b == 2 && helper(a) == 2) printf("chain ok\n");
    else printf("chain bad\n");

    t = (a == 1 && helper(a) == 2);
    printf("t=%d\n", t);

    c = (a == 0 || side(b) == 4);
    printf("c=%d\n", c);

    if (c != 0 && side(3) == 6 && helper(9) == 10) printf("or ok\n");
    else printf("or bad\n");

    return 0;
}
