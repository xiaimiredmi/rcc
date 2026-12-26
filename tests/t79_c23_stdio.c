#include <stdio.h>
int main(void) {
    FILE *f = fopen("/tmp/rcc_t79.txt", "w");
    fprintf(f, "hello %d\n", 42);
    int vb = setvbuf(f, 0, 0, 0);
    fclose(f);
    f = fopen("/tmp/rcc_t79.txt", "r");
    char buf[32];
    fgets(buf, 32, f);
    long after = ftell(f);
    rewind(f);
    long start = ftell(f);
    fseek(f, 1, 0);
    int c = fgetc(f);
    fclose(f);
    printf("%d %d %d %d\n", vb, (int)after, (int)start, c);
    return 0;
}
