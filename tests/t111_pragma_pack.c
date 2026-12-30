/* #pragma pack: the packing level caps member alignment and the struct
   alignment, push/pop restores the previous level, and pack() resets. */
#include <stdio.h>
#include <stddef.h>

struct Plain { char c; int i; double d; };

#pragma pack(1)
struct P1 { char c; int i; double d; };

#pragma pack(2)
struct P2 { char c; int i; double d; };

#pragma pack(push, 4)
struct P4 { char c; int i; double d; };
#pragma pack(pop)

#pragma pack()
struct Reset { char c; int i; double d; };

/* A packed struct nested inside a packed struct keeps the outer level. */
#pragma pack(1)
struct Inner { char c; int i; };
struct Outer { char c; struct Inner in; double d; };
#pragma pack()

int main(void) {
    printf("plain %zu %zu %zu %zu\n", sizeof(struct Plain),
           offsetof(struct Plain, i), offsetof(struct Plain, d),
           sizeof(struct Plain));
    printf("p1 %zu %zu %zu\n", sizeof(struct P1),
           offsetof(struct P1, i), offsetof(struct P1, d));
    printf("p2 %zu %zu %zu\n", sizeof(struct P2),
           offsetof(struct P2, i), offsetof(struct P2, d));
    printf("p4 %zu %zu %zu\n", sizeof(struct P4),
           offsetof(struct P4, i), offsetof(struct P4, d));
    printf("reset %zu\n", sizeof(struct Reset));
    printf("outer %zu %zu %zu\n", sizeof(struct Outer),
           offsetof(struct Outer, in), offsetof(struct Outer, d));

    /* field access still reads and writes the right bytes */
    struct P1 a;
    a.c = 'x';
    a.i = 0x11223344;
    a.d = 2.5;
    printf("fields %c %x %.2f\n", a.c, a.i, a.d);
    return 0;
}
