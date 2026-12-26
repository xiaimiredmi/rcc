#include <stdio.h>
#include <time.h>
int main(void) {
    long t1 = time(0);
    struct timespec ts;
    int ok = timespec_get(&ts, 1);
    long c = clock();
    printf("%d %d\n", ok, t1 > 1000000000L);
    printf("%d %d\n", c >= 0, ts.tv_sec > 1000000000L);
    return 0;
}
