#include <stdio.h>

/* pp-number：预处理阶段 1s 是合法 pp-number，宏定义/拼接上下文必须接受，
   不在定义期报非法后缀。 */
#define SYNC_LEVEL_1() 1s
#define CAT(a, b) a##b
#define PASTE_SYNC() CAT(1, s)

/* 内核内建在裸 gcc 下无定义，这里给本地桩供参照编译器链接；
   rcc 分派把 __memory_barrier() 识别为内建编译器屏障（no-op，不生成指令）。 */
static void __memory_barrier(void) {}

static void barrier(void) {
    __memory_barrier();
}

int main(void) {
    barrier();
    int a = 123;
    unsigned long b = 456UL;
    printf("%d %lu\n", a, b);
    return 0;
}
