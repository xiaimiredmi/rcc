#include <stdio.h>
#include <stdatomic.h>
int main(void) {
    atomic_int x;
    atomic_init(&x, 5);
    atomic_store(&x, 10);
    int loaded = atomic_load(&x);
    int old = atomic_fetch_add(&x, 3);
    int old2 = atomic_fetch_sub(&x, 4);
    atomic_int y;
    atomic_init(&y, 42);
    int want = 42;
    int ok = atomic_compare_exchange_strong(&y, &want, 7);
    printf("%d %d %d %d %d %d\n", loaded, old, old2, ok, y, atomic_is_lock_free(&x));
    return 0;
}
