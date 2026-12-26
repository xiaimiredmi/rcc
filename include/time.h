#ifndef _RCC_TIME_H
#define _RCC_TIME_H

struct timespec {
    long tv_sec;
    long tv_nsec;
};

#define TIME_UTC 1

long time(long *t);
long clock(void);
int timespec_get(struct timespec *ts, int base);

#endif
