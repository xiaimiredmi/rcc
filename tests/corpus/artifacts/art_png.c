/* 1024x1024 RGB PNG, deflate "stored" blocks.
   Streamed: only one row plus one 64 KB block live in memory at a time,
   so it runs inside a small static heap. Own adler32 and crc32. */
#include <stdio.h>
#include <string.h>

#define W 1024u
#define H 1024u
#define ROWSZ (1u + W * 3u)
#define RAWSZ (ROWSZ * H)

static void put32(unsigned char *p, unsigned v) {
    p[0] = (unsigned char)((v >> 24) & 0xff);
    p[1] = (unsigned char)((v >> 16) & 0xff);
    p[2] = (unsigned char)((v >> 8) & 0xff);
    p[3] = (unsigned char)(v & 0xff);
}

static unsigned crctab[256];

static void crc_init(void) {
    unsigned n, k, c;
    for (n = 0; n < 256; n++) {
        c = n;
        for (k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320u ^ (c >> 1)) : (c >> 1);
        crctab[n] = c;
    }
}

static unsigned crc_state;

static void crc_feed(const unsigned char *b, unsigned len) {
    unsigned i;
    for (i = 0; i < len; i++) crc_state = crctab[(crc_state ^ b[i]) & 0xff] ^ (crc_state >> 8);
}

static unsigned char row[ROWSZ];
static unsigned char blk[65536];
static unsigned row_idx = ROWSZ;   /* force a fill on the first take() */
static unsigned rows_done;

static void fill_row(void) {
    unsigned x;
    row[0] = 0;
    for (x = 0; x < W; x++) {
        unsigned char *px = row + 1 + x * 3;
        px[0] = (unsigned char)((x * 4u + rows_done) & 255u);
        px[1] = (unsigned char)(((x ^ rows_done) >> 2) & 255u);
        px[2] = (unsigned char)((rows_done * 3u + (x >> 3)) & 255u);
    }
    row_idx = 0;
    rows_done++;
}

/* next n bytes of the filtered raw stream; returns how many were produced */
static unsigned take(unsigned char *dst, unsigned n) {
    unsigned got = 0;
    while (got < n) {
        unsigned avail;
        if (row_idx >= ROWSZ) {
            if (rows_done >= H) break;
            fill_row();
        }
        avail = ROWSZ - row_idx;
        if (avail > n - got) avail = n - got;
        memcpy(dst + got, row + row_idx, avail);
        row_idx += avail;
        got += avail;
        if (row_idx >= ROWSZ && rows_done >= H) break;
    }
    return got;
}

int main(void) {
    unsigned a = 1, b = 0, i, off, zlen, nblk, produced;
    unsigned char zhead[2], trailer[4];
    unsigned char hdr[25];
    FILE *f;

    crc_init();
    zlen = 2 + ((RAWSZ + 65534u) / 65535u) * 5u + RAWSZ + 4u;

    f = fopen("art_png.png", "wb");
    if (!f) { printf("cannot create art_png.png\n"); return 1; }

    memcpy(hdr, "\x89PNG\r\n\x1a\n", 8);
    fwrite(hdr, 1, 8, f);

    put32(hdr, 13);
    memcpy(hdr + 4, "IHDR", 4);
    put32(hdr + 8, W);
    put32(hdr + 12, H);
    hdr[16] = 8;
    hdr[17] = 2;
    hdr[18] = 0;
    hdr[19] = 0;
    hdr[20] = 0;
    crc_state = 0xffffffffu;
    crc_feed(hdr + 4, 17);
    put32(hdr + 21, crc_state ^ 0xffffffffu);
    fwrite(hdr, 1, 25, f);

    put32(hdr, zlen);
    memcpy(hdr + 4, "IDAT", 4);
    fwrite(hdr, 1, 8, f);
    crc_state = 0xffffffffu;
    crc_feed(hdr + 4, 4);

    zhead[0] = 0x78;
    zhead[1] = 0x01;
    crc_feed(zhead, 2);
    fwrite(zhead, 1, 2, f);

    nblk = (RAWSZ + 65534u) / 65535u;
    off = 0;
    for (i = 0; i < nblk; i++) {
        unsigned len = RAWSZ - off;
        if (len > 65535u) len = 65535u;
        produced = take(blk + 5, len);
        if (produced != len) { printf("stream underrun at block %u\n", i); return 1; }
        blk[0] = (i + 1 == nblk) ? 1 : 0;
        blk[1] = (unsigned char)(len & 0xff);
        blk[2] = (unsigned char)((len >> 8) & 0xff);
        blk[3] = (unsigned char)((~len) & 0xff);
        blk[4] = (unsigned char)(((~len) >> 8) & 0xff);
        for (unsigned k = 0; k < len; k++) {
            a = (a + blk[5 + k]) % 65521u;
            b = (b + a) % 65521u;
        }
        crc_feed(blk, len + 5);
        fwrite(blk, 1, len + 5, f);
        off += len;
    }

    trailer[0] = (unsigned char)((b >> 8) & 0xff);
    trailer[1] = (unsigned char)(b & 0xff);
    trailer[2] = (unsigned char)((a >> 8) & 0xff);
    trailer[3] = (unsigned char)(a & 0xff);
    crc_feed(trailer, 4);
    fwrite(trailer, 1, 4, f);
    put32(hdr, crc_state ^ 0xffffffffu);
    fwrite(hdr, 1, 4, f);

    put32(hdr, 0);
    memcpy(hdr + 4, "IEND", 4);
    crc_state = 0xffffffffu;
    crc_feed(hdr + 4, 4);
    put32(hdr + 8, crc_state ^ 0xffffffffu);
    fwrite(hdr, 1, 12, f);

    fclose(f);
    printf("art_png.png written (%u bytes payload)\n", zlen);
    return 0;
}
