#ifndef _RCC_STDIO_H
#define _RCC_STDIO_H

#include <stddef.h>

typedef struct _RCC_FILE FILE;

extern FILE *stdin;
extern FILE *stdout;
extern FILE *stderr;

int printf(char *fmt, ...);
int fprintf(FILE *f, char *fmt, ...);
int sprintf(char *buf, char *fmt, ...);
int snprintf(char *buf, unsigned long n, char *fmt, ...);
int puts(char *s);
int putchar(int c);
int getchar(void);

int scanf(char *fmt, ...);
int sscanf(char *s, char *fmt, ...);
int fscanf(FILE *f, char *fmt, ...);

FILE *fopen(char *path, char *mode);
int fclose(FILE *f);
int fgetc(FILE *f);
int fputc(int c, FILE *f);
char *fgets(char *s, int n, FILE *f);
int fputs(char *s, FILE *f);
unsigned long fread(void *p, unsigned long sz, unsigned long n, FILE *f);
unsigned long fwrite(void *p, unsigned long sz, unsigned long n, FILE *f);
int fseek(FILE *f, long off, int whence);
long ftell(FILE *f);
void rewind(FILE *f);
int setvbuf(FILE *f, char *buf, int mode, unsigned long size);
int feof(FILE *f);
int fflush(FILE *f);
int remove(char *path);
int rename(char *a, char *b);
void perror(char *s);

#define EOF (-1)
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2

#endif
