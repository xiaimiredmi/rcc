#include <stdio.h>

#define __bitwise
#define __scanf(a, b)
#define __printf(a, b)

typedef unsigned int __bitwise __le32;
typedef unsigned short __bitwise __le16;

extern int __scanf(int a, int b);

struct S {
    int x;
    int y;
};

int main(void) {
    struct S sp = {7, 3};
    typeof(struct S *) p = &sp;
    __le32 v = (__le32)sp.x;
    __le16 w = (__le16)sp.y;
    __le32 c = (__le32){5};
    printf("%d %d %d %d %d\n", sp.x, p->y, (int)v, (int)w, (int)c);
    return 0;
}
