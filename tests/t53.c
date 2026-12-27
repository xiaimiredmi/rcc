#include <stdio.h>
#include <stdlib.h>

int main(void) {
    FILE *fd;
    char a[50];

    printf("file to delete: ");
    scanf("%49s", a);

    fd = fopen(a, "r");
    if (fd != NULL) {
        fclose(fd);
        if (remove(a) == 0) {
            printf("removed\n");
        } else {
            printf("remove failed\n");
        }
    } else {
        printf("no such file, cannot open\n");
        return 1;
    }

    /* Check again: after removal the file must not open for reading. */
    fd = fopen(a, "r");
    if (fd == NULL) {
        printf("check: file is gone\n");
    } else {
        fclose(fd);
        printf("check: file still present, remove did not take effect\n");
    }

    return 0;
}
