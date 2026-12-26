#include <stdio.h>

#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define SQUARE(x) ((x) * (x))
#define DEBUG 1
#define STR(x) #x
#define EMPTY
#define LOOP(n) for (i = 0; i < (n); i++)

int main(void) {
#ifdef DEBUG
    printf("debug=on\n");
#else
    printf("debug=off\n");
#endif

#if DEBUG > 0 && defined(DEBUG)
    printf("value=%d\n", DEBUG);
#else
    printf("value=?\n");
#endif

#undef DEBUG
#ifdef DEBUG
    printf("still defined\n");
#endif

    printf("%d %d\n", MAX(3, 7), SQUARE(5));
    printf("%s\n", STR(hello));
    printf("%d\n", MAX(SQUARE(2), 3));

    int i, s = 0;
    LOOP(5) { s += i; }
    printf("s=%d\n", s);
    EMPTY
    printf("done\n");
    return 0;
}
