#include <stdio.h>
int main(void) {
    int *p = nullptr;
    printf("%d %d\n", p == 0, (int)sizeof(nullptr));
    if (p != nullptr)
        return 1;
    return 0;
}
