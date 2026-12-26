#include <stdio.h>

int g_counter = 42;
int g_arr[4] = {1, 2, 3, 4};
char g_msg[] = "global string";
char *g_ptr = "pointer to literal";
static int g_hidden = 7;
long g_big = 1234567890123L;

struct cfg { int level; char *name; };
struct cfg g_cfg = {3, "config"};

int main(void) {
    printf("%d\n", g_counter);
    g_counter++;
    printf("%d %d %d %d\n", g_arr[0], g_arr[1], g_arr[2], g_arr[3]);
    printf("%s %d\n", g_msg, sizeof(g_msg));
    printf("%s\n", g_ptr);
    printf("%d\n", g_hidden);
    printf("%ld\n", g_big);
    printf("%d %s\n", g_cfg.level, g_cfg.name);
    g_arr[2] = 30;
    printf("%d\n", g_arr[2]);
    return 0;
}
