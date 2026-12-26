#include <stdio.h>

int main(void) {
    int x = 5;
    typeof_unqual(const int) y = x + 1;
    typeof(int) z = y * 2;
    printf("%d %d\n", y, z);
    return 0;
}
