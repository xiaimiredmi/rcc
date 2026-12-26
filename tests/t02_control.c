#include <stdio.h>

int collatz(int n) {
    int steps = 0;
    while (n != 1) {
        if (n % 2 == 0) n = n / 2;
        else n = 3 * n + 1;
        steps++;
    }
    return steps;
}

int main(void) {
    int i, sum = 0;
    for (i = 0; i < 10; i++) {
        if (i == 3) continue;
        if (i == 8) break;
        sum += i;
    }
    printf("sum=%d\n", sum);

    i = 0;
    do {
        i += 2;
    } while (i < 9);
    printf("i=%d\n", i);

    for (i = 1; i <= 6; i++) {
        switch (i) {
        case 1: printf("one "); break;
        case 2:
        case 3: printf("two-or-three "); break;
        case 4: printf("four "); break;
        default: printf("other ");
        }
    }
    printf("\n");

    printf("collatz(27)=%d\n", collatz(27));
    return 0;
}
