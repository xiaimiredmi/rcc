#ifndef _RCC_TIME_H
#define _RCC_TIME_H

/* 64-bit on every rcc target, including Windows where `long` is 32 bits. */
typedef long long time_t;

struct timespec {
    time_t tv_sec;
    long long tv_nsec;
};

struct tm {
    int tm_sec;
    int tm_min;
    int tm_hour;
    int tm_mday;
    int tm_mon;
    int tm_year;
    int tm_wday;
    int tm_yday;
    int tm_isdst;
};

#define TIME_UTC 1
#define CLOCKS_PER_SEC 1000000

time_t time(time_t *t);
long clock(void);
int timespec_get(struct timespec *ts, int base);
struct tm *gmtime(time_t *t);
/* rcc has no timezone database: localtime reports UTC, like gmtime. */
struct tm *localtime(time_t *t);
time_t mktime(struct tm *tm);
double difftime(time_t t1, time_t t0);
unsigned long strftime(char *buf, unsigned long cap, char *fmt, struct tm *tm);
char *asctime(struct tm *tm);
char *ctime(time_t *t);

#endif