#include <stdio.h>
#include <stdbit.h>

int main(void) {
    printf("%d %d %d\n", stdc_leading_ones(0xF0000000u), stdc_trailing_ones(0x7u),
           stdc_count_zeros(0xFFFF0000u));
    printf("%d %d\n", stdc_first_leading_zero(0xFFFFFF00u), stdc_first_trailing_zero(0xFFFFFFFEu));
    printf("%d %d %d\n", stdc_leading_zeros(0x1u), stdc_bit_width(0x100u), stdc_bit_ceil(5u));
    return 0;
}
