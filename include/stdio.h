#ifndef _RCC_STDIO_H
#define _RCC_STDIO_H

#include <stddef.h>

typedef struct _RCC_FILE FILE;

extern FILE *stdin;
extern FILE *stdout;
extern FILE *stderr;

int printf(char *fmt, ...);
int fprintf(FILE *f, char *fmt, ...);
int vprintf(char *fmt, void *ap);
int vfprintf(FILE *f, char *fmt, void *ap);
int vsprintf(char *buf, char *fmt, void *ap);
int vsnprintf(char *buf, unsigned long n, char *fmt, void *ap);
int sprintf(char *buf, char *fmt, ...);
int snprintf(char *buf, unsigned long n, char *fmt, ...);
int puts(char *s);
int putchar(int c);
int getchar(void);
int putc(int c, FILE *f);
int getc(FILE *f);

int scanf(char *fmt, ...);
int sscanf(char *s, char *fmt, ...);
int fscanf(FILE *f, char *fmt, ...);
int vscanf(char *fmt, void *ap);
int vsscanf(char *s, char *fmt, void *ap);
int vfscanf(FILE *f, char *fmt, void *ap);

FILE *fopen(char *path, char *mode);
FILE *freopen(char *path, char *mode, FILE *f);
FILE *tmpfile(void);
char *tmpnam(char *s);
int fclose(FILE *f);
int fgetc(FILE *f);
int fputc(int c, FILE *f);
char *fgets(char *s, int n, FILE *f);
int fputs(char *s, FILE *f);
int ungetc(int c, FILE *f);
unsigned long fread(void *p, unsigned long sz, unsigned long n, FILE *f);
unsigned long fwrite(void *p, unsigned long sz, unsigned long n, FILE *f);
int fseek(FILE *f, long off, int whence);
long ftell(FILE *f);
void rewind(FILE *f);
int setbuf(FILE *f, char *buf);
int setvbuf(FILE *f, char *buf, int mode, unsigned long size);
int feof(FILE *f);
int ferror(FILE *f);
void clearerr(FILE *f);
int fflush(FILE *f);
int fgetpos(FILE *f, void *pos);
int fsetpos(FILE *f, void *pos);
int fileno(FILE *f);
int remove(char *path);
int rename(char *a, char *b);
void perror(char *s);

/* fpos_t must match the host C runtime exactly: the runtime writes through
   the pointer, so a size mismatch silently smashes the caller's stack.
   Windows x64 (ucrt) uses a 64-bit integer; glibc and musl use a struct that
   holds an offset plus a multibyte state. */
#if defined(_WIN64)
typedef long long fpos_t;
#elif defined(__LP64__) || defined(__x86_64__) || defined(__aarch64__) || defined(__arm__) || defined(__i386__)
typedef struct { long __pos; char __state[8]; } fpos_t;
#else
typedef long fpos_t;
#endif

#define EOF (-1)
#define BUFSIZ 8192
#define FOPEN_MAX 16
#define FILENAME_MAX 4096
#define L_tmpnam 20
#define TMP_MAX 238328
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2
#define _IOFBF 0
#define _IOLBF 1
#define _IONBF 2

#endif
