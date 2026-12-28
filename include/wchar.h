#ifndef _RCC_WCHAR_H
#define _RCC_WCHAR_H

#include <stddef.h>

/* Types only: the compiler has no wide-character library yet, so the wcs
 * functions are deliberately not declared here. */
typedef int wint_t;
typedef struct __rcc_mbstate { int state; } mbstate_t;

#define WEOF ((wint_t)-1)
#define WCHAR_MIN (-2147483647 - 1)
#define WCHAR_MAX 2147483647

#endif
