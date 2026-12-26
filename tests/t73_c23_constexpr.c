#include <stdio.h>
int main(void) {
    constexpr int N = 5;
    int a[N];
    for (int i = 0; i < N; i++) a[i] = i;
    int s = 0;
    for (int i = 0; i < N; i++) s += a[i];
    switch (s) {
    case 10: printf("ten\n"); break;
    default: printf("other\n");
    }
    switch (N) {
    case 5: printf("five\n"); break;
    default: printf("no\n");
    }
    printf("%d %d\n", N, s);
    return 0;
}
