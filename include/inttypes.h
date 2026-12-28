#ifndef _RCC_INTTYPES_H
#define _RCC_INTTYPES_H

#include <stdint.h>

struct __rcc_imaxdiv { intmax_t quot; intmax_t rem; };
typedef struct __rcc_imaxdiv imaxdiv_t;

#if defined(__LP64__) && !defined(_WIN64)
#define __RCC_I64LEN "l"
#else
#define __RCC_I64LEN "ll"
#endif
#define __RCC_U64LEN __RCC_I64LEN "u"
#define __RCC_O64LEN __RCC_I64LEN "o"
#define __RCC_X64LEN __RCC_I64LEN "x"

#define PRId8 "d"
#define PRId16 "d"
#define PRId32 "d"
#define PRId64 __RCC_I64LEN "d"
#define PRIi8 "i"
#define PRIi16 "i"
#define PRIi32 "i"
#define PRIi64 __RCC_I64LEN "i"
#define PRIu8 "u"
#define PRIu16 "u"
#define PRIu32 "u"
#define PRIu64 __RCC_U64LEN
#define PRIo8 "o"
#define PRIo16 "o"
#define PRIo32 "o"
#define PRIo64 __RCC_O64LEN
#define PRIx8 "x"
#define PRIx16 "x"
#define PRIx32 "x"
#define PRIx64 __RCC_X64LEN
#define PRIX8 "X"
#define PRIX16 "X"
#define PRIX32 "X"
#define PRIX64 __RCC_I64LEN "X"

#define SCNd8 "hhd"
#define SCNd16 "hd"
#define SCNd32 "d"
#define SCNd64 __RCC_I64LEN "d"
#define SCNu8 "hhu"
#define SCNu16 "hu"
#define SCNu32 "u"
#define SCNu64 __RCC_U64LEN
#define SCNx8 "hhx"
#define SCNx16 "hx"
#define SCNx32 "x"
#define SCNx64 __RCC_X64LEN

#if defined(__LP64__) && !defined(_WIN64)
#define PRIdPTR "ld"
#define PRIiPTR "li"
#define PRIuPTR "lu"
#define PRIxPTR "lx"
#define PRIXPTR "lX"
#define PRIdMAX "ld"
#define PRIiMAX "li"
#define PRIuMAX "lu"
#define PRIxMAX "lx"
#define SCNdPTR "ld"
#define SCNuPTR "lu"
#elif defined(_WIN64)
#define PRIdPTR "lld"
#define PRIiPTR "lli"
#define PRIuPTR "llu"
#define PRIxPTR "llx"
#define PRIXPTR "llX"
#define PRIdMAX "lld"
#define PRIiMAX "lli"
#define PRIuMAX "llu"
#define PRIxMAX "llx"
#define SCNdPTR "lld"
#define SCNuPTR "llu"
#else
#define PRIdPTR "d"
#define PRIiPTR "i"
#define PRIuPTR "u"
#define PRIxPTR "x"
#define PRIXPTR "X"
#define PRIdMAX "lld"
#define PRIiMAX "lli"
#define PRIuMAX "llu"
#define PRIxMAX "llx"
#define SCNdPTR "d"
#define SCNuPTR "u"
#endif

intmax_t imaxabs(intmax_t v);
intmax_t strtoimax(const char *s, char **end, int base);
uintmax_t strtoumax(const char *s, char **end, int base);

#endif
