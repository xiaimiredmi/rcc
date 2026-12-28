#ifndef _RCC_UCHAR_H
#define _RCC_UCHAR_H

#include <stddef.h>
#include <stdint.h>

/* char16_t and char32_t are keywords in this compiler, so they are not
 * typedef'd here. */
typedef struct __rcc_mbstate16 { int state; } mbstate_t;

#define __STDC_UTF_16__ 1
#define __STDC_UTF_32__ 1

#endif
