#include <stdio.h>
#include <stdbool.h>

/* Empty annotation macro: it must expand in sibling positions, not be blocked as still expanding. */
#define __bitwise
#define __force
typedef __bitwise unsigned int be32;
typedef __bitwise unsigned int le32;
typedef __bitwise unsigned short le16;

/* Object-like alias of a function-like macro: the rescan must see the following '. */
#define __cpu_to_le16(x) ((le16)(__u16)(x))
#define cpu_to_le16 __cpu_to_le16
typedef unsigned short __u16;

/* After redefinition, #if must use the newest value. */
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
