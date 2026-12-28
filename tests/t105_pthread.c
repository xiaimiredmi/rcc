/* POSIX threads: the objects in <pthread.h> carry the system ABI layout, so
 * four workers can share a mutex-protected counter and keep separate copies of
 * a thread-local variable. */
#include <pthread.h>
#include <stdio.h>

static _Thread_local int slot;
static int total;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;

static void *worker(void *arg) {
    long id = (long)arg;
    slot = (int)id * 100;
    for (int i = 0; i < 250; i++) {
        pthread_mutex_lock(&lock);
        total++;
        pthread_mutex_unlock(&lock);
    }
    if (slot != (int)id * 100) {
        return (void *)-1L;
    }
    return (void *)(long)slot;
}

int main(void) {
    pthread_t t[4];
    for (long i = 0; i < 4; i++) {
        if (pthread_create(&t[i], 0, worker, (void *)i) != 0) {
            printf("create failed\n");
            return 1;
        }
    }
    for (int i = 0; i < 4; i++) {
        void *r = 0;
        pthread_join(t[i], &r);
        printf("thread %d slot %ld\n", i, (long)r);
    }
    printf("total %d\n", total);
    printf("main slot %d\n", slot);
    return 0;
}
