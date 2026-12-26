#include <stdio.h>
#include <stdint.h>

uint8_t g_u8[] = {0x10, 0x20, 0x30, 0x40};
int g_int[] = {10, 20, 30, 40, 50};
unsigned char g_uc[] = {0x51, 0x52, 0x53};
int g_2d[][3] = {{1, 2, 3}, {4, 5, 6}};

struct Point { int a; int b; };
struct Point g_pt[] = {{1, 2}, {3, 4}, {5, 6}};

struct Blob { int tag; uint8_t data[4]; };
struct Blob g_blob = {7, {0x0a, 0x0b, 0x0c, 0x0d}};

int main(void) {
    uint8_t l_u8[] = {0x10, 0x20, 0x30, 0x40};
    int l_int[] = {10, 20, 30, 40, 50};
    char l_ch[] = {0x41, 0x42, 0x43};
    unsigned char l_uc[] = {0x61, 0x62, 0x63};
    static uint8_t s_u8[] = {0x0f, 0x1f, 0x2f};
    uint16_t l_u16[] = {0x1111, 0x2222, 0x3333};
    int l_2d[][3] = {{7, 8, 9}, {10, 11, 12}};
    int part[4] = {1, 2};
    struct Point l_pt[] = {{100, 200}, {300, 400}};
    struct Blob l_blob = {9, {0x11, 0x12, 0x13, 0x14}};
    char str[] = "hello";

    printf("g_u8 %02x %02x %02x %02x\n", g_u8[0], g_u8[1], g_u8[2], g_u8[3]);
    printf("g_int %d %d %d %d %d\n", g_int[0], g_int[1], g_int[2], g_int[3], g_int[4]);
    printf("g_uc %02x %02x %02x\n", g_uc[0], g_uc[1], g_uc[2]);
    printf("g_2d %d %d %d %d %d %d\n", g_2d[0][0], g_2d[0][1], g_2d[0][2], g_2d[1][0], g_2d[1][1], g_2d[1][2]);
    printf("g_pt %d %d %d %d %d %d\n", g_pt[0].a, g_pt[0].b, g_pt[1].a, g_pt[1].b, g_pt[2].a, g_pt[2].b);
    printf("g_blob %d %02x %02x %02x %02x\n", g_blob.tag, g_blob.data[0], g_blob.data[1], g_blob.data[2], g_blob.data[3]);

    printf("l_u8 %02x %02x %02x %02x\n", l_u8[0], l_u8[1], l_u8[2], l_u8[3]);
    printf("l_int %d %d %d %d %d\n", l_int[0], l_int[1], l_int[2], l_int[3], l_int[4]);
    printf("l_ch %02x %02x %02x\n", (unsigned char)l_ch[0], (unsigned char)l_ch[1], (unsigned char)l_ch[2]);
    printf("l_uc %02x %02x %02x\n", l_uc[0], l_uc[1], l_uc[2]);
    printf("s_u8 %02x %02x %02x\n", s_u8[0], s_u8[1], s_u8[2]);
    printf("l_u16 %04x %04x %04x\n", l_u16[0], l_u16[1], l_u16[2]);
    printf("l_2d %d %d %d %d\n", l_2d[0][0], l_2d[0][2], l_2d[1][0], l_2d[1][2]);
    printf("part %d %d %d %d\n", part[0], part[1], part[2], part[3]);
    printf("l_pt %d %d %d %d\n", l_pt[0].a, l_pt[0].b, l_pt[1].a, l_pt[1].b);
    printf("l_blob %d %02x %02x %02x %02x\n", l_blob.tag, l_blob.data[0], l_blob.data[1], l_blob.data[2], l_blob.data[3]);
    printf("str %s\n", str);
    return 0;
}
