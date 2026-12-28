#include <stdio.h>
#include <pthread.h>
#include <stdatomic.h>

static atomic_int counter;
static atomic_long wide;
static atomic_flag lock_flag;

static void *worker(void *arg) {
    for (int i = 0; i < 1000; i++) {
        atomic_fetch_add(&counter, 1);
        atomic_fetch_add(&wide, 2);
    }
    return (void *)((long)arg + 1);
}

int main(void) {
    pthread_t th[4];
    for (long i = 0; i < 4; i++)
        pthread_create(&th[i], (void *)0, worker, (void *)i);
    for (int i = 0; i < 4; i++) {
        void *r = (void *)0;
        pthread_join(th[i], &r);
        printf("join %ld\n", (long)r);
    }
    printf("counter %d wide %ld\n", atomic_load(&counter), atomic_load(&wide));

    int expected = 4000;
    int ok = atomic_compare_exchange_strong(&counter, &expected, 7);
    printf("cas %d %d %d\n", ok, atomic_load(&counter), expected);

    expected = 1000;
    ok = atomic_compare_exchange_strong(&counter, &expected, 9);
    printf("cas2 %d %d %d\n", ok, expected, atomic_load(&counter));

    int old = atomic_exchange(&counter, 21);
    printf("xchg %d %d\n", old, atomic_load(&counter));

    atomic_flag_clear(&lock_flag);
    int first = atomic_flag_test_and_set(&lock_flag);
    int second = atomic_flag_test_and_set(&lock_flag);
    printf("flag %d %d\n", first, second);

    int x = atomic_fetch_xor(&counter, 3);
    printf("xor %d %d\n", x, atomic_load(&counter));
    int o = atomic_fetch_or(&counter, 8);
    printf("or %d %d\n", o, atomic_load(&counter));
    int a = atomic_fetch_and(&counter, 12);
    printf("and %d %d\n", a, atomic_load(&counter));

    atomic_thread_fence(memory_order_seq_cst);
    return 0;
}
