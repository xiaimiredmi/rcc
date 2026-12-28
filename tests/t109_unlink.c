#include <stdio.h>
#include <unistd.h>

int main(void) {
    const char *name = "t109_unlink_tmp.txt";
    FILE *f = fopen(name, "w");
    if (!f) {
        printf("create failed\n");
        return 1;
    }
    fputs("payload", f);
    fclose(f);
    printf("created=%d\n", fopen(name, "r") != NULL ? 1 : 0);
    printf("unlink=%d\n", unlink(name));
    printf("gone=%d\n", fopen(name, "r") == NULL ? 1 : 0);
    printf("unlink_again=%d\n", unlink(name));
    return 0;
}
