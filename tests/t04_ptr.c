#include <stdio.h>

void swap(int *a, int *b) {
    int t = *a;
    *a = *b;
    *b = t;
}

int sum_array(int *p, int n) {
    int s = 0;
    int i;
    for (i = 0; i < n; i++) s += p[i];
    return s;
}

int main(void) {
    int x = 1, y = 2;
    swap(&x, &y);
    printf("%d %d\n", x, y);

    int a[5] = {10, 20, 30, 40, 50};
    printf("%d\n", sum_array(a, 5));
    int *p = a;
    printf("%d %d %d\n", *p, *(p + 2), p[4]);
    p += 3;
    printf("%d %d\n", *p, p - a);

    int *q = &a[1];
    printf("%d\n", *(q - 1));
    *q = 99;
    printf("%d\n", a[1]);

    int **pp = &p;
    printf("%d\n", **pp);
    return 0;
}
