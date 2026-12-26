#include <stdio.h>

union word {
    int i;
    char bytes[4];
};

enum op { OP_ADD, OP_SUB, OP_MUL, OP_DIV };

int apply(enum op o, int a, int b) {
    switch (o) {
    case OP_ADD: return a + b;
    case OP_SUB: return a - b;
    case OP_MUL: return a * b;
    case OP_DIV: return b != 0 ? a / b : 0;
    }
    return 0;
}

struct shape {
    int kind;
    union { int radius; int side; } u;
};

int main(void) {
    union word w;
    w.i = 0x41424344;
    printf("%c %c %c %c\n", w.bytes[0], w.bytes[1], w.bytes[2], w.bytes[3]);
    printf("%d\n", sizeof(union word));

    printf("%d %d %d %d\n", apply(OP_ADD, 7, 3), apply(OP_SUB, 7, 3),
           apply(OP_MUL, 7, 3), apply(OP_DIV, 7, 3));

    struct shape s;
    s.kind = 1;
    s.u.radius = 5;
    printf("%d %d\n", s.kind, s.u.radius);
    return 0;
}
