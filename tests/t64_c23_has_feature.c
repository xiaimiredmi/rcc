#include <stdio.h>

#if !__has_include(<stdio.h>)
#error "expected stdio.h to be available"
#endif
#if __has_include("rcc-nonexistent-header-xyz.h")
#error "unexpected header found"
#endif
#if !__has_builtin(__builtin_expect)
#error "expected __builtin_expect"
#endif
#if __has_builtin(__builtin_nonexistent_xyz)
#error "unexpected builtin"
#endif
#if !__has_attribute(packed)
#error "expected packed attribute"
#endif
#if __has_c_attribute(nonexistent_xyz_attr)
#error "unexpected standard attribute"
#endif

int main(void) {
    printf("ok\n");
    return 0;
}
