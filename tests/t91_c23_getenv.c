#include <stdio.h>
#include <stdlib.h>

int main(void) {
    char *path = getenv("PATH");
    printf("%d\n", path != 0);
    return 0;
}
