#include <stdio.h>

#if __STDC_VERSION__ < 201710L
#error "expected a C17-or-newer __STDC_VERSION__"
#endif

#ifndef __linux__
#error "expected __linux__"
#endif
#ifndef __x86_64__
#error "expected __x86_64__"
#endif

int main(void) {
    printf("%d %d %d %d\n", __STDC__, __STDC_HOSTED__, __SIZEOF_POINTER__,
           __CHAR_BIT__);
    printf("%d\n", __STDC_VERSION__ >= 201710L);
    printf("%s\n", __FILE__);
    printf("%d\n", __LINE__);
    return 0;
}
