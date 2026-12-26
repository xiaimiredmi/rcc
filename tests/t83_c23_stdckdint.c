#include <stdio.h>
#include <stdckdint.h>
int main(void) {
    int r;
    int ov1 = ckd_add(&r, 2147483647, 1);
    int ov2 = ckd_add(&r, 10, 20);
    int ov3 = ckd_sub(&r, -2147483647 - 1, 1);
    int ov4 = ckd_mul(&r, 100000, 100000);
    unsigned int u;
    int ov5 = ckd_add(&u, 4294967295u, 1u);
    long l;
    int ov6 = ckd_mul(&l, 1000000000L, 1000000000L);
    printf("%d %d %d %d %d %d\n", ov1, ov2, ov3, ov4, ov5, ov6);
    return 0;
}
