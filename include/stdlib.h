#ifndef _RCC_STDLIB_H
#define _RCC_STDLIB_H

#include <stddef.h>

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
long strtol(char *s, char **end, int base);
unsigned long strtoul(char *s, char **end, int base);
long long strtoll(char *s, char **end, int base);
unsigned long long strtoull(char *s, char **end, int base);
double strtod(char *s, char **end);
double atof(char *s);
void qsort(void *base, unsigned long nmemb, unsigned long size, int (*cmp)(void *, void *));
void *bsearch(void *key, void *base, unsigned long nmemb, unsigned long size, int (*cmp)(void *, void *));
int atexit(void (*fn)(void));
char *getenv(char *name);
int system(char *cmd);
int abs(int x);
long labs(long x);
int rand(void);
void srand(unsigned int seed);

#define EXIT_SUCCESS 0
#define EXIT_FAILURE 1

#endif
