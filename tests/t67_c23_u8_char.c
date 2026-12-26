#include <stdio.h>
int main(void) {
    printf("%d %d %d\n", u8'a', (int)sizeof(u8'a'), (int)sizeof('a'));
    return 0;
}
