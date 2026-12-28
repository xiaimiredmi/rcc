#ifndef _RCC_UNISTD_H
#define _RCC_UNISTD_H

/* POSIX names rcc actually implements. Anything else is absent on purpose:
   an undeclared name is an explicit error instead of a link failure much later. */

int unlink(char *path);
void _exit(int code);

#ifndef _WIN32
/* write(2) is part of the system C library on POSIX targets and is not part of
   the self-contained Windows runtime, so it is only declared where it exists. */
long write(int fd, char *buf, unsigned long n);
#endif

#endif
