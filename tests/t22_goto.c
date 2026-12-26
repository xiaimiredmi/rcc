#include <stdio.h>

int main(void) {
    int i = 0, sum = 0;

loop:
    if (i > 5) goto done;
    sum += i;
    i++;
    goto loop;
done:
    printf("%d %d\n", i, sum);

    for (i = 0; i < 5; i++) {
        if (i == 2) goto skip;
        printf("%d ", i);
    skip:;
    }
    printf("\n");

    i = 0;
again:
    i++;
    if (i < 3) goto again;
    printf("i=%d\n", i);

    {
        int n = 0;
    inner:
        n++;
        if (n < 4) goto inner;
        printf("n=%d\n", n);
    }
    return 0;
}
