/* 20 s mono 16-bit 44.1 kHz WAV, triangle + square mix, no libm. */
#include <stdio.h>
#include <string.h>

static void put32(unsigned char *p, unsigned v) {
    p[0] = (unsigned char)(v & 0xff);
    p[1] = (unsigned char)((v >> 8) & 0xff);
    p[2] = (unsigned char)((v >> 16) & 0xff);
    p[3] = (unsigned char)((v >> 24) & 0xff);
}
static void put16(unsigned char *p, unsigned v) {
    p[0] = (unsigned char)(v & 0xff);
    p[1] = (unsigned char)((v >> 8) & 0xff);
}

int main(void) {
    const unsigned rate = 44100;
    const unsigned secs = 20;
    const unsigned total = rate * secs;
    const unsigned datasz = total * 2;
    unsigned char hdr[44];
    unsigned char buf[4096];
    unsigned i, n, k;
    FILE *f;

    memcpy(hdr, "RIFF", 4);
    put32(hdr + 4, 36 + datasz);
    memcpy(hdr + 8, "WAVEfmt ", 8);
    put32(hdr + 16, 16);
    put16(hdr + 20, 1);
    put16(hdr + 22, 1);
    put32(hdr + 24, rate);
    put32(hdr + 28, rate * 2);
    put16(hdr + 32, 2);
    put16(hdr + 34, 16);
    memcpy(hdr + 36, "data", 4);
    put32(hdr + 40, datasz);

    f = fopen("art_wav.wav", "wb");
    if (!f) { printf("cannot create art_wav.wav\n"); return 1; }
    fwrite(hdr, 1, 44, f);

    for (i = 0; i < total; ) {
        n = 0;
        while (n + 2 <= sizeof buf && i < total) {
            int ph = (int)(i % 441);
            int tri = ph < 220 ? ph : 440 - ph;      /* 0..220 */
            int sq = (i % 200) < 100 ? 60 : -60;
            int v = (int)(((long)tri - 110) * 120) + sq * 8;
            if (v > 32000) v = 32000;
            if (v < -32000) v = -32000;
            put16(buf + n, (unsigned)(v & 0xffff));
            n += 2;
            i++;
        }
        fwrite(buf, 1, n, f);
    }
    fclose(f);
    (void)k;
    printf("art_wav.wav written\n");
    return 0;
}
