#include <stdio.h>

int classify(int v) {
    switch (v) {
        case 1 ... 3:
            return 10;
        case 4 ... 6:
            return 20;
        default:
            return 0;
    }
}

int main(void) {
    printf("%d %d %d\n", classify(1), classify(4), classify(9));
    return 0;
}
