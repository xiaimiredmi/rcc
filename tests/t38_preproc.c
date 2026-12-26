#include <stdio.h>
#include <stdbool.h>

#ifdef CONFIG_X
#unknown directive skipped in inactive branch
#endif

#define EMPTY()
EMPTY();
;

__signed__ int s = -7;
_Bool b1 = 1;
bool b2 = 0;

int main(void) {
    printf("%d %d %d\n", s, (int)b1, (int)b2);
    return 0;
}
