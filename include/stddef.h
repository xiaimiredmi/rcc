/* <stddef.h> follows the __need_* protocol of GCC and the system headers: a
   caller may define __need_size_t, __need_ptrdiff_t, __need_wchar_t,
   __need_wint_t, __need_NULL, __need_max_align_t or __need_offsetof before
   including this file and then wants just that one name. glibc's <stdlib.h> for
   instance asks for wchar_t only, so honoring the protocol is what makes the
   host headers usable. Each definition carries its own guard so a real include
   earlier in the same translation unit does not cause a redefinition. */

#if defined(__need_size_t) && !defined(_RCC_SIZE_T_DEFINED)
typedef
#if defined(__rcc_ilp32_abi__)
unsigned int
#elif defined(_WIN64)
unsigned long long
#else
unsigned long
#endif
size_t;
#define _RCC_SIZE_T_DEFINED 1
#endif
#undef __need_size_t

#if defined(__need_ptrdiff_t) && !defined(_RCC_PTRDIFF_T_DEFINED)
typedef
#if defined(__rcc_ilp32_abi__)
int
#elif defined(_WIN64)
long long
#else
long
#endif
ptrdiff_t;
#define _RCC_PTRDIFF_T_DEFINED 1
#endif
#undef __need_ptrdiff_t

#if defined(__need_wchar_t) && !defined(_RCC_WCHAR_T_DEFINED)
typedef
#if defined(_WIN32) || defined(_WIN64)
unsigned short
#else
int
#endif
wchar_t;
#define _RCC_WCHAR_T_DEFINED 1
#endif
#undef __need_wchar_t

#if defined(__need_wint_t) && !defined(_RCC_WINT_T_DEFINED)
typedef
#if defined(_WIN32) || defined(_WIN64)
unsigned short
#else
unsigned int
#endif
wint_t;
#define _RCC_WINT_T_DEFINED 1
#endif
#undef __need_wint_t

#if defined(__need_max_align_t) && !defined(_RCC_MAX_ALIGN_T_DEFINED)
typedef struct {
    long long __rcc_max_ll;
    long double __rcc_max_ld;
} max_align_t;
#define _RCC_MAX_ALIGN_T_DEFINED 1
#endif
#undef __need_max_align_t

#if defined(__need_NULL)
#define NULL ((void *)0)
#endif
#undef __need_NULL

#if defined(__need_offsetof)
#define offsetof(type, member) __builtin_offsetof(type, member)
#endif
#undef __need_offsetof

#if !defined(_RCC_STDDEF_H)
#define _RCC_STDDEF_H 1

#if !defined(_RCC_SIZE_T_DEFINED)
typedef
#if defined(__rcc_ilp32_abi__)
unsigned int
#elif defined(_WIN64)
unsigned long long
#else
unsigned long
#endif
size_t;
#define _RCC_SIZE_T_DEFINED 1
#endif

#if !defined(_RCC_PTRDIFF_T_DEFINED)
typedef
#if defined(__rcc_ilp32_abi__)
int
#elif defined(_WIN64)
long long
#else
long
#endif
ptrdiff_t;
#define _RCC_PTRDIFF_T_DEFINED 1
#endif

#if !defined(_RCC_WCHAR_T_DEFINED)
typedef
#if defined(_WIN32) || defined(_WIN64)
unsigned short
#else
int
#endif
wchar_t;
#define _RCC_WCHAR_T_DEFINED 1
#endif

#if __STDC_VERSION__ >= 202311L
typedef void *nullptr_t;
#endif

#if __STDC_VERSION__ >= 202000L
#define unreachable() __builtin_unreachable()
#endif

#if !defined(_RCC_MAX_ALIGN_T_DEFINED)
typedef struct {
    long long __rcc_max_ll;
    long double __rcc_max_ld;
} max_align_t;
#define _RCC_MAX_ALIGN_T_DEFINED 1
#endif

#define NULL ((void *)0)
#define offsetof(type, member) __builtin_offsetof(type, member)
#define _offsetof(type, member) __builtin_offsetof(type, member)

#endif
