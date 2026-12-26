#include <stdio.h>

constexpr int N = 5;
constexpr int M = N * 2;

int main(void) {
    int a[N];
    for (int i = 0; i < N; i++) a[i] = i;
    int s = 0;
    for (int i = 0; i < N; i++) s += a[i];
    switch (M) {
    case 10: printf("ten\n"); break;
    default: printf("no\n");
    }
    printf("%d %d\n", N, s);
    return 0;
}
