#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void bubble(int *a, int n) {
    int i, j;
    for (i = 0; i < n - 1; i++)
        for (j = 0; j < n - 1 - i; j++)
            if (a[j] > a[j + 1]) {
                int t = a[j];
                a[j] = a[j + 1];
                a[j + 1] = t;
            }
}

int main(void) {
    int n = 8;
    int *a = malloc(sizeof(int) * n);
    int i;
    int seed = 12345;
    for (i = 0; i < n; i++) {
        seed = (seed * 1103515245 + 12345) & 0x7fffffff;
        a[i] = seed % 100;
    }
    bubble(a, n);
    for (i = 0; i < n; i++) printf("%d ", a[i]);
    printf("\n");

    char *s = malloc(16);
    strcpy(s, "heap");
    printf("%s %d\n", s, strlen(s));
    free(s);
    free(a);
    return 0;
}
