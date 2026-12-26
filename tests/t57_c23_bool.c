#include <stdio.h>
int main(void) {
    bool b = true;
    bool c = false;
    printf("%d %d %d\n", b, c, (int)sizeof(bool));
    return b && !c ? 0 : 1;
}
