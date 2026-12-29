#ifndef _RCC_STDLIB_H
#define _RCC_STDLIB_H

#include <stddef.h>

typedef struct { int quot; int rem; } div_t;
typedef struct { long long quot; long long rem; } ldiv_t;
typedef struct { long long quot; long long rem; } lldiv_t;

void *malloc(unsigned long n);
void *calloc(unsigned long n, unsigned long sz);
void *realloc(void *p, unsigned long n);
void free(void *p);
void *aligned_alloc(unsigned long align, unsigned long size);
void free_sized(void *p, unsigned long size);
void free_aligned_sized(void *p, unsigned long align, unsigned long size);

void exit(int code);
void abort(void);
int atoi(char *s);
long atol(char *s);
long long atoll(char *s);
long strtol(char *s, char **end, int base);
unsigned long strtoul(char *s, char **end, int base);
long long strtoll(char *s, char **end, int base);
unsigned long long strtoull(char *s, char **end, int base);
double strtod(char *s, char **end);
/* strtof returns float in xmm0 and strtold returns long double on the x87
 * stack; the C library of the Linux dynamic target and rcc do not agree on
 * either. Both are derived from strtod here, which returns a plain double. */
static float strtof(char *s, char **end) {
    return (float)strtod(s, end);
}

static long double strtold(char *s, char **end) {
    return (long double)strtod(s, end);
}
double atof(char *s);
void qsort(void *base, unsigned long nmemb, unsigned long size, int (*cmp)(void *, void *));
void *bsearch(void *key, void *base, unsigned long nmemb, unsigned long size, int (*cmp)(void *, void *));
int atexit(void (*fn)(void));
char *getenv(char *name);
int system(char *cmd);
int abs(int x);
long labs(long x);
long long llabs(long long x);
/* div/ldiv/lldiv return a struct by value. On the Linux dynamic target the C
 * library returns it in registers while rcc passes a hidden pointer, so these
 * are implemented here as inline C: the caller and the callee are then compiled
 * by rcc itself and the two sides always agree. */
static div_t div(int a, int b) {
    div_t r;
    r.quot = a / b;
    r.rem = a % b;
    return r;
}

static ldiv_t ldiv(long long a, long long b) {
    ldiv_t r;
    r.quot = a / b;
    r.rem = a % b;
    return r;
}

static lldiv_t lldiv(long long a, long long b) {
    lldiv_t r;
    r.quot = a / b;
    r.rem = a % b;
    return r;
}
int rand(void);
void srand(unsigned int seed);

#define EXIT_SUCCESS 0
#define EXIT_FAILURE 1
#define RAND_MAX 32767

#endif