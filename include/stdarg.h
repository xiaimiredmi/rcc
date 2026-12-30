/* <stdarg.h> for rcc.

   Two inclusion modes matter here. A normal #include defines `va_list` and the
   va_* macros. glibc's <stdio.h> instead defines `__need___va_list` and
   includes this header only to obtain the `__gnuc_va_list` type that its own
   prototypes use; the header must hand that type over, clear the request flag
   and leave the macros for the normal include that follows. So the type lives
   outside the macro guard and is defined exactly once per translation unit. */

#ifndef _RCC_VA_LIST_TYPE
#define _RCC_VA_LIST_TYPE

#if defined(__x86_64__) && defined(__linux__) && defined(__rcc__)
struct __rcc_va_list {
    unsigned int gp;
    unsigned int fp;
    char *over;
    char *save;
};
typedef struct __rcc_va_list __gnuc_va_list[1];
#elif defined(__aarch64__) && defined(__rcc__)
struct __rcc_va_a64 {
    char *__stack;
    char *__gr_top;
    char *__vr_top;
    int __gr_offs;
    int __vr_offs;
};
typedef struct __rcc_va_a64 __gnuc_va_list[1];
#elif defined(__arm__) && defined(__rcc__)
struct __rcc_va_arm {
    char *gp;
    char *gp_end;
    char *fp;
    char *fp_end;
    char *stk;
};
typedef struct __rcc_va_arm __gnuc_va_list[1];
#elif defined(__GNUC__)
typedef __builtin_va_list __gnuc_va_list;
#else
typedef char *__gnuc_va_list;
#endif

#endif

#if defined(__need___va_list)
#undef __need___va_list
#else
#ifndef _RCC_STDARG_H
#define _RCC_STDARG_H

#if defined(__x86_64__) && defined(__linux__) && defined(__rcc__)

/* The System V ABI passes unnamed arguments in registers, so the callee keeps
   a register save area and the descriptor below decides where the next
   integer or floating argument comes from. */
typedef struct __rcc_va_list va_list[1];

#define __rcc_va_p(ap) ((struct __rcc_va_list *)(void *)(ap))

static struct __rcc_va_list *__rcc_va_init(struct __rcc_va_list *ap, void *src) {
    char *d = (char *)ap;
    char *s = (char *)src;
    unsigned long i;
    for (i = 0; i < sizeof(struct __rcc_va_list); i++) {
        d[i] = s[i];
    }
    return ap;
}

static void *__rcc_va_gp(struct __rcc_va_list *ap, unsigned long sz) {
    char *p;
    if (ap->gp < 48U) {
        p = ap->save + ap->gp;
        ap->gp += 8U;
        return p;
    }
    p = ap->over;
    ap->over += (sz + 7UL) & ~7UL;
    return p;
}

static void *__rcc_va_fp(struct __rcc_va_list *ap, unsigned long sz) {
    char *p;
    if (ap->fp < 176U) {
        p = ap->save + ap->fp;
        ap->fp += 16U;
        return p;
    }
    p = ap->over;
    ap->over += (sz + 7UL) & ~7UL;
    return p;
}

/* A float argument arrives as a double, and only the floating types take the
   xmm path; every integer and pointer form walks the integer area. */
#define __rcc_va_is_fp(type) \
    _Generic((type)0, float: 1, double: 1, long double: 1, default: 0)

#define va_start(ap, last) \
    ((void)__rcc_va_init(__rcc_va_p(ap), (void *)&__rcc__va))
#define va_arg(ap, type)                                                     \
    (*(type *)(__rcc_va_is_fp(type)                                          \
                   ? __rcc_va_fp(__rcc_va_p(ap), sizeof(type))                \
                   : __rcc_va_gp(__rcc_va_p(ap), sizeof(type))))
#define va_end(ap) ((void)0)
#define va_copy(dst, src) ((void)__rcc_va_init(__rcc_va_p(dst), (void *)(src)))

#elif defined(__aarch64__) && defined(__rcc__)

/* AAPCS64 hands unnamed arguments over in x0..x7 and v0..v7, so the callee
   spills those registers into its frame and publishes the descriptor below. */
typedef struct __rcc_va_a64 va_list[1];

#define __rcc_va_p(ap) ((struct __rcc_va_a64 *)(void *)(ap))

static void __rcc_va_copy_a64(void *dst, void *src) {
    char *d = (char *)dst;
    char *s = (char *)src;
    unsigned long i;
    for (i = 0; i < sizeof(struct __rcc_va_a64); i++) {
        d[i] = s[i];
    }
}

static void *__rcc_va_gp_a64(struct __rcc_va_a64 *ap, unsigned long sz) {
    char *p;
    if (ap->__gr_offs < 0) {
        p = ap->__gr_top + ap->__gr_offs;
        ap->__gr_offs += 8;
        return p;
    }
    p = ap->__stack;
    ap->__stack += (sz + 7UL) & ~7UL;
    return p;
}

static void *__rcc_va_fp_a64(struct __rcc_va_a64 *ap, unsigned long sz) {
    char *p;
    if (ap->__vr_offs < 0) {
        p = ap->__vr_top + ap->__vr_offs;
        ap->__vr_offs += 16;
        return p;
    }
    p = ap->__stack;
    ap->__stack += (sz + 7UL) & ~7UL;
    return p;
}

#define __rcc_va_is_fp_a64(type) \
    _Generic((type)0, float: 1, double: 1, long double: 1, default: 0)

#define va_start(ap, last) \
    ((void)__rcc_va_copy_a64((void *)(ap), (void *)&__rcc__va))
#define va_arg(ap, type)                                                     \
    (*(type *)(__rcc_va_is_fp_a64(type)                                      \
                   ? __rcc_va_fp_a64(__rcc_va_p(ap), sizeof(type))           \
                   : __rcc_va_gp_a64(__rcc_va_p(ap), sizeof(type))))
#define va_end(ap) ((void)0)
#define va_copy(dst, src) \
    ((void)__rcc_va_copy_a64((void *)(dst), (void *)(src)))

#elif defined(__arm__) && defined(__rcc__)

/* AAPCS32 hands unnamed arguments over in r0..r3 and d0..d7, so the callee
   keeps copies in its frame and the descriptor below decides which copy the
   next argument comes from. */
typedef struct __rcc_va_arm va_list[1];

#define __rcc_va_p(ap) ((struct __rcc_va_arm *)(void *)(ap))

static void __rcc_va_copy_arm(void *dst, void *src) {
    char *d = (char *)dst;
    char *s = (char *)src;
    unsigned long i;
    for (i = 0; i < sizeof(struct __rcc_va_arm); i++) {
        d[i] = s[i];
    }
}

static void *__rcc_va_gp_arm(struct __rcc_va_arm *ap, unsigned long sz) {
    char *p;
    if (ap->gp < ap->gp_end) {
        p = ap->gp;
        ap->gp += 4;
        return p;
    }
    p = ap->stk;
    ap->stk += (sz + 3UL) & ~3UL;
    return p;
}

static void *__rcc_va_fp_arm(struct __rcc_va_arm *ap, unsigned long sz) {
    char *p;
    if (ap->fp < ap->fp_end) {
        p = ap->fp;
        ap->fp += 8;
        return p;
    }
    p = ap->stk;
    ap->stk += (sz + 3UL) & ~3UL;
    return p;
}

#define __rcc_va_is_fp_arm(type) \
    _Generic((type)0, float: 1, double: 1, long double: 1, default: 0)

#define va_start(ap, last) \
    ((void)__rcc_va_copy_arm((void *)(ap), (void *)&__rcc__va))
#define va_arg(ap, type)                                                     \
    (*(type *)(__rcc_va_is_fp_arm(type)                                      \
                   ? __rcc_va_fp_arm(__rcc_va_p(ap), sizeof(type))           \
                   : __rcc_va_gp_arm(__rcc_va_p(ap), sizeof(type))))
#define va_end(ap) ((void)0)
#define va_copy(dst, src) \
    ((void)__rcc_va_copy_arm((void *)(dst), (void *)(src)))

#elif defined(__GNUC__)

typedef __builtin_va_list va_list;

#define va_start(ap, last) __builtin_va_start(ap, last)
#define va_arg(ap, type) __builtin_va_arg(ap, type)
#define va_end(ap) __builtin_va_end(ap)
#define va_copy(dst, src) __builtin_va_copy(dst, src)

#elif defined(__rcc_win64_abi__)

/* Win64: the caller lays the four argument registers into the shadow slots in
   order, so the unnamed arguments follow the last named one at eight-byte
   steps, exactly as MSVC's va_list walks them. */
typedef char *va_list;

#define va_start(ap, last) ((ap) = (char *)&(last) + 8)
#define va_arg(ap, type) (*(type *)(((ap) += 8) - 8))
#define va_end(ap) ((void)0)
#define va_copy(dst, src) ((dst) = (src))

#elif defined(__rcc_ilp32_abi__)

/* Stack-passed arguments in four-byte slots; an eight-byte value takes two
   slots. rcc's 32-bit callers push the values back to back, so the walk is a
   plain pointer step. */
typedef char *va_list;

static char *__rcc_va_slot32(char **ap, unsigned long sz) {
    unsigned long step = sz > 4UL ? 8UL : 4UL;
    char *p = *ap;
    *ap = p + step;
    return p;
}

#define va_start(ap, last) ((ap) = (char *)&(last) + 4)
#define va_arg(ap, type) (*(type *)(__rcc_va_slot32(&(ap), sizeof(type))))
#define va_end(ap) ((void)0)
#define va_copy(dst, src) ((dst) = (src))

#else

typedef char *va_list;

#define va_start(ap, last) ((ap) = (char *)&(last))
#define va_arg(ap, type) (*(type *)((ap) += sizeof(type)))
#define va_end(ap) ((void)0)
#define va_copy(dst, src) ((dst) = (src))

#endif

#endif
#endif
