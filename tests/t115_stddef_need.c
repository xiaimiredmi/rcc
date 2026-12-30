/* <stddef.h> must honor the __need_* protocol that system headers use: a caller
   defines __need_wchar_t (or the other names) and then wants exactly that one
   typedef. A later plain #include <stddef.h> still has to deliver the full set,
   and neither path may cause a redefinition. */
#define __need_wchar_t
#define __need_ptrdiff_t
#include <stddef.h>

#include <stdio.h>
#include <stddef.h>

int main(void) {
    wchar_t w = 65;
    ptrdiff_t d = -3;
    size_t s = 7;
    printf("%d %ld %lu\n", (int)w, (long)d, (unsigned long)s);
    printf("null %d\n", NULL == 0);
    printf("offset %lu\n", (unsigned long)offsetof(struct { char c; int i; }, i));
    return 0;
}
