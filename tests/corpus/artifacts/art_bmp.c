/* 1024x1024 24-bit BMP, deterministic plasma without libm. */
#include <stdio.h>
#include <string.h>

static void put32(unsigned char *p, unsigned v) {
    p[0] = (unsigned char)(v & 0xff);
    p[1] = (unsigned char)((v >> 8) & 0xff);
    p[2] = (unsigned char)((v >> 16) & 0xff);
    p[3] = (unsigned char)((v >> 24) & 0xff);
}

int main(void) {
    const int w = 1024, h = 1024;
    const unsigned rowsz = (unsigned)(w * 3 + ((4 - (w * 3) % 4) % 4));
    const unsigned imgsz = rowsz * (unsigned)h;
    unsigned char hdr[54];
    unsigned char row[4096];
    int y, x;
    FILE *f;

    memset(hdr, 0, sizeof hdr);
    hdr[0] = 'B'; hdr[1] = 'M';
    put32(hdr + 2, 54 + imgsz);
    put32(hdr + 10, 54);
    put32(hdr + 14, 40);
    put32(hdr + 18, (unsigned)w);
    put32(hdr + 22, (unsigned)h);
    hdr[26] = 1;
    hdr[28] = 24;
    put32(hdr + 34, imgsz);

    f = fopen("art_bmp.bmp", "wb");
    if (!f) { printf("cannot create art_bmp.bmp\n"); return 1; }
    fwrite(hdr, 1, 54, f);

    for (y = 0; y < h; y++) {
        int n = 0;
        for (x = 0; x < w; x++) {
            int a = (x * 3 + y * 5) & 255;
            int b = ((x * x) >> 6) + (y << 1);
            int c = ((x ^ y) & 63) * 4;
            row[n++] = (unsigned char)(a & 255);
            row[n++] = (unsigned char)(b & 255);
            row[n++] = (unsigned char)(c & 255);
        }
        while ((unsigned)n < rowsz) row[n++] = 0;
        fwrite(row, 1, (unsigned)n, f);
    }
    fclose(f);
    printf("art_bmp.bmp written\n");
    return 0;
}
