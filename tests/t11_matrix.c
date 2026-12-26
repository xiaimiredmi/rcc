#include <stdio.h>

int g_m[3][3];

int main(void) {
    int i, j;
    for (i = 0; i < 3; i++)
        for (j = 0; j < 3; j++)
            g_m[i][j] = i * 3 + j;

    for (i = 0; i < 3; i++) {
        for (j = 0; j < 3; j++) printf("%d ", g_m[i][j]);
        printf("\n");
    }

    int local[2][4];
    for (i = 0; i < 2; i++)
        for (j = 0; j < 4; j++)
            local[i][j] = i * 10 + j;
    printf("%d %d\n", local[0][0], local[1][3]);
    printf("%d\n", sizeof(local));

    int (*row);
    row = g_m[1];
    printf("%d\n", row[2]);
    return 0;
}
