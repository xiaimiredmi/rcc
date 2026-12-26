#include <stdio.h>
#include <stddef.h>
int main(void) {
    nullptr_t p = nullptr;
    printf("%d %d\n", p == nullptr, (int)sizeof(nullptr_t));
    return 0;
}
