#include <stdio.h>

_Thread_local int tls_global = 10;
__thread int tls_global2 = 20;

int bump(void) {
    static _Thread_local int tls_local = 5;
    tls_local += 1;
    return tls_local;
}

int main(void) {
    int b1 = bump();
    int b2 = bump();
    int b3 = bump();
    printf("%d %d %d %d %d\n", tls_global, tls_global2, b1, b2, b3);
    return 0;
}
