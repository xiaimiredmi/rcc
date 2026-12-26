/* 200000 rows of synthetic records, written in 16 KB chunks. */
#include <stdio.h>
#include <string.h>

int main(void) {
    char buf[16384];
    char line[256];
    int rows = 200000;
    int i, n, len;
    FILE *f = fopen("art_csv.csv", "wb");
    if (!f) { printf("cannot create art_csv.csv\n"); return 1; }

    n = 0;
    len = sprintf(buf, "id,name,qty,price_cents,ratio,active\n");
    n = len;
    for (i = 0; i < rows; i++) {
        len = sprintf(line, "%d,item_%04d,%d,%d,%d.%02d,%s\n",
                      i, i % 9973, (i * 7) % 500, 199 + (i % 4000),
                      (i % 100), (i * 37) % 100, (i & 1) ? "true" : "false");
        if (n + len > (int)sizeof buf) {
            fwrite(buf, 1, (unsigned)n, f);
            n = 0;
        }
        memcpy(buf + n, line, (unsigned)len);
        n += len;
    }
    if (n > 0) fwrite(buf, 1, (unsigned)n, f);
    fclose(f);
    printf("art_csv.csv written (%d rows)\n", rows);
    return 0;
}
