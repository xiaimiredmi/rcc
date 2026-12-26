#include <stdio.h>

void quicksort(int *a, int lo, int hi) {
    if (lo >= hi) return;
    int pivot = a[(lo + hi) / 2];
    int i = lo, j = hi;
    while (i <= j) {
        while (a[i] < pivot) i++;
        while (a[j] > pivot) j--;
        if (i <= j) {
            int t = a[i]; a[i] = a[j]; a[j] = t;
            i++; j--;
        }
    }
    quicksort(a, lo, j);
    quicksort(a, i, hi);
}

int bsearch(int *a, int n, int key) {
    int lo = 0, hi = n - 1;
    while (lo <= hi) {
        int mid = (lo + hi) / 2;
        if (a[mid] == key) return mid;
        if (a[mid] < key) lo = mid + 1;
        else hi = mid - 1;
    }
    return -1;
}

void reverse(char *s) {
    int n = 0;
    while (s[n]) n++;
    int i;
    for (i = 0; i < n / 2; i++) {
        char t = s[i];
        s[i] = s[n - 1 - i];
        s[n - 1 - i] = t;
    }
}

int main(void) {
    int a[10] = {9, 3, 7, 1, 8, 2, 6, 4, 5, 0};
    quicksort(a, 0, 9);
    int i;
    for (i = 0; i < 10; i++) printf("%d", a[i]);
    printf("\n");
    printf("%d %d %d\n", bsearch(a, 10, 7), bsearch(a, 10, 0), bsearch(a, 10, 99));

    char buf[16] = "abcdef";
    reverse(buf);
    printf("%s\n", buf);

    int primes = 0;
    for (i = 2; i < 100; i++) {
        int j, isp = 1;
        for (j = 2; j * j <= i; j++) if (i % j == 0) { isp = 0; break; }
        primes += isp;
    }
    printf("primes<100=%d\n", primes);
    return 0;
}
