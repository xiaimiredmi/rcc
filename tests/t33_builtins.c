#include <stdio.h>
#include <string.h>

struct S { int a; char b; };

int main(void) {
    int x = __builtin_expect(1, 0);
    int c = __builtin_constant_p(42);
    int c2 = __builtin_constant_p(x);
    int t = __builtin_types_compatible_p(int, int);
    int t2 = __builtin_types_compatible_p(int, char);
    int o = __builtin_offsetof(struct S, b);
    int v = __builtin_choose_expr(1, 7, 9);
    char d[8], s[8] = "abcdefg";
    __builtin_memcpy(d, s, 8);
    __builtin_memset(d, 'z', 3);
    int m = __builtin_memcmp(d, s, 1);
    printf("%d %d %d %d %d %d %d %d\n", x, c, c2, t, t2, o, v, m);
    return 0;
}
