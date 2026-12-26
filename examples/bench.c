/* bench.c - compare rcc / gcc / clang on speed and binary size.
 * Uses only the language subset rcc supports, so all three build the same
 * source.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define N 1000000

static char sieve[N + 1];
static int  arr[20000];

static int fib(int n) {
    if (n < 2) return n;
    return fib(n - 1) + fib(n - 2);
}

static int sieve_count(void) {
    int i, j, c = 0;
    for (i = 0; i <= N; i++) sieve[i] = 1;
    sieve[0] = 0;
    sieve[1] = 0;
    for (i = 2; (long)i * i <= N; i++) {
        if (sieve[i]) {
            for (j = i * i; j <= N; j += i) sieve[j] = 0;
        }
    }
    for (i = 2; i <= N; i++) if (sieve[i]) c++;
    return c;
}

static int sort_work(void) {
    int i, j;
    long sum = 0;
    for (i = 0; i < 20000; i++) arr[i] = (i * 7919) % 100003;   /* no overflow, avoids unsigned semantics differences */
    for (i = 1; i < 20000; i++) {
        int key = arr[i];
        j = i - 1;
        while (j >= 0 && arr[j] > key) {
            arr[j + 1] = arr[j];
            j--;
        }
        arr[j + 1] = key;
    }
    for (i = 0; i < 20000; i++) sum += arr[i];
    return (int)(sum % 1000003);
}

static int string_work(void) {
    char buf[256];
    int i, k, total = 0;
    for (k = 0; k < 20000; k++) {
        sprintf(buf, "item-%d-%d", k, k * 7);
        for (i = 0; buf[i]; i++) total += buf[i];
        total += (int)strlen(buf);
    }
    return total % 100003;
}

static int matrix_work(void) {
    static int a[64][64];
    static int b[64][64];
    static int c[64][64];
    int i, j, k, tr = 0;
    for (i = 0; i < 64; i++)
        for (j = 0; j < 64; j++) {
            a[i][j] = (i + j) % 7;
            b[i][j] = (i * 2 + j) % 5;
        }
    for (i = 0; i < 64; i++)
        for (j = 0; j < 64; j++) {
            int s = 0;
            for (k = 0; k < 64; k++) s += a[i][k] * b[k][j];
            c[i][j] = s;
        }
    for (i = 0; i < 64; i++) tr += c[i][i];
    return tr % 100003;
}

int main(void) {
    int a, b, c, d, e;
    a = sieve_count();
    b = sort_work();
    c = string_work();
    d = matrix_work();
    e = fib(27);
    printf("sieve=%d sort=%d str=%d mat=%d fib=%d\n", a, b, c, d, e);
    return 0;
}