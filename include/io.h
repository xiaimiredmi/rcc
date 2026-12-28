#ifndef _RCC_IO_H
#define _RCC_IO_H

/* The part of the MSVC <io.h> surface that rcc implements.
   MSVC exposes both spellings, so <io.h> + <unistd.h> together accept the same
   code that clang-cl accepts on Windows. */

int unlink(char *path);
int _unlink(char *path);

#endif
