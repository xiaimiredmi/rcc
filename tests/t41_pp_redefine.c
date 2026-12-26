#include <stdio.h>
#include <stdbool.h>

/* 空注解宏：多个兄弟位置都应被展开（不被"正在展开"守卫误拦）。 */
#define __bitwise
#define __force
typedef __bitwise unsigned int be32;
typedef __bitwise unsigned int le32;
typedef __bitwise unsigned short le16;

/* 对象式别名指向函数式宏：重扫后函数式宏应识别紧随的 '('。 */
#define __cpu_to_le16(x) ((le16)(__u16)(x))
#define cpu_to_le16 __cpu_to_le16
typedef unsigned short __u16;

/* 重定义后 #if 必须取最新值。 */
#define HZ 250
#undef HZ
#define HZ 250
#if HZ >= 192 && HZ < 384
#else
#error "HZ redefine in #if evaluated incorrectly"
#endif

int main(void) {
    unsigned short v = 7;
    le16 r = cpu_to_le16(v);
    printf("%u\n", (unsigned)r);
    return 0;
}
