#ifndef _RCC_STDARG_H
#define _RCC_STDARG_H

#if defined(__x86_64__) && defined(__linux__) && defined(__rcc__)

/* The System V ABI passes unnamed arguments in registers, so the callee keeps
   a register save area and the descriptor below decides where the next
   integer or floating argument comes from. */
struct __rcc_va_list {
    unsigned int gp;
    unsigned int fp;
    char *over;
    char *save;
};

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

#else

typedef char *va_list;

#define va_start(ap, last) ((ap) = (char *)&(last))
#define va_arg(ap, type) (*(type *)((ap) += sizeof(type)))
#define va_end(ap) ((void)0)
#define va_copy(dst, src) ((dst) = (src))

#endif

#endif
