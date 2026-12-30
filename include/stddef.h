#ifndef _RCC_STDDEF_H
#define _RCC_STDDEF_H

#if defined(_WIN64) || defined(_WIN32)
/* LLP64: long is 32 bits, pointer-sized types must use long long */
typedef unsigned long long size_t;
typedef long long ptrdiff_t;
#else
typedef unsigned long size_t;
typedef long ptrdiff_t;
#endif

#if __STDC_VERSION__ >= 202311L
typedef void *nullptr_t;
#endif

#if __STDC_VERSION__ >= 202000L
#define unreachable() __builtin_unreachable()
#endif

#define NULL ((void *)0)
#define offsetof(type, member) __builtin_offsetof(type, member)
#define _offsetof(type, member) __builtin_offsetof(type, member)

#endif
