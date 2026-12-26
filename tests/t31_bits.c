#include <stdio.h>
#include <stdbit.h>

static void show(unsigned x) {
    printf("%u: z=%d tz=%d ones=%d w=%d floor=%u ceil=%u single=%d lo=%d to=%d\n",
        x,
        stdc_leading_zeros(x), stdc_trailing_zeros(x), stdc_count_ones(x),
        stdc_bit_width(x), stdc_bit_floor(x), stdc_bit_ceil(x),
        stdc_has_single_bit(x), stdc_first_leading_one(x),
        stdc_first_trailing_one(x));
}

int main(void) {
    show(0u);
    show(1u);
    show(7u);
    show(255u);
    show(256u);
    show(0x80000000u);

    unsigned long lm = 0x30ul;
    printf("ul: ones=%d w=%d single=%d\n",
        stdc_count_ones_ul(lm), stdc_bit_width_ul(lm),
        stdc_has_single_bit_ul(lm));
    return 0;
}
