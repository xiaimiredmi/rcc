/* #if must evaluate function-like macros that are already defined, and a
   header whose first directive is a "#ifndef X / #error / #endif" block must
   not be mistaken for an include guard. */
#include <stdio.h>

#define RCC_TEST_STARTING_HEADER 1
#include "t112_guard_header.h"

#define WRAP(x) ((x) + 1)
#define FEATURE 1
#define ENABLED(v) ((v) ? 1 : 0)

#if ENABLED(FEATURE)
#define PICKED "enabled"
#else
#define PICKED "disabled"
#endif

#if WRAP(1) == 2
#define SUM_OK 1
#else
#define SUM_OK 0
#endif

#if defined(WRAP) && WRAP(4) > 3
#define DEFINED_OK 1
#else
#define DEFINED_OK 0
#endif

int main(void) {
    printf("guarded %d\n", GUARDED_VALUE);
    printf("picked %s\n", PICKED);
    printf("sum %d defined %d\n", SUM_OK, DEFINED_OK);
#if WRAP(9) == 10
    printf("inline ok\n");
#endif
    return 0;
}
