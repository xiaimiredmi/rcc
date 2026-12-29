#ifndef _RCC_STRING_H
#define _RCC_STRING_H

#include <stddef.h>

unsigned long strlen(char *s);
unsigned long strnlen(char *s, unsigned long maxlen);
int strcmp(char *a, char *b);
int strncmp(char *a, char *b, unsigned long n);
char *strcpy(char *d, char *s);
char *strncpy(char *d, char *s, unsigned long n);
char *strcat(char *d, char *s);
char *strncat(char *d, char *s, unsigned long n);
char *strchr(char *s, int c);
char *strrchr(char *s, int c);
char *strstr(char *h, char *n);
char *strdup(char *s);
char *strndup(char *s, unsigned long n);
char *strtok(char *s, char *delim);
char *strerror(int errnum);
unsigned long strspn(char *s, char *accept);
unsigned long strcspn(char *s, char *reject);
char *strpbrk(char *s, char *accept);
int strcoll(char *a, char *b);
int strcasecmp(char *a, char *b);
int strncasecmp(char *a, char *b, unsigned long n);
void *memccpy(void *d, void *s, int c, unsigned long n);
void *memchr(void *s, int c, unsigned long n);
void *memset(void *p, int c, unsigned long n);
void *memcpy(void *d, void *s, unsigned long n);
void *memmove(void *d, void *s, unsigned long n);
int memcmp(void *a, void *b, unsigned long n);

#endif