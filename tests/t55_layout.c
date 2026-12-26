#include <stdio.h>

struct Plain {
    char a;
    int b;
    char c;
};

struct __attribute__((packed)) Packed {
    char a;
    int b;
    char c;
};

struct Aligned16 {
    char a;
    int b;
} __attribute__((aligned(16)));

struct Nested {
    struct Plain p;
    char d;
};

struct PackedNested {
    struct Packed p;
    char d;
} __attribute__((packed));

struct MemberAlign {
    char a;
    int x __attribute__((aligned(8)));
    char b;
};

union U {
    int i;
    long l;
};

static void line(const char *name, unsigned long sz, unsigned long oa,
                 unsigned long ob, unsigned long oc) {
    printf("%s size=%lu off.a=%lu off.b=%lu off.c=%lu\n", name, sz, oa, ob, oc);
}

int main(void) {
    line("Plain", (unsigned long)sizeof(struct Plain),
         (unsigned long)__builtin_offsetof(struct Plain, a),
         (unsigned long)__builtin_offsetof(struct Plain, b),
         (unsigned long)__builtin_offsetof(struct Plain, c));
    line("Packed", (unsigned long)sizeof(struct Packed),
         (unsigned long)__builtin_offsetof(struct Packed, a),
         (unsigned long)__builtin_offsetof(struct Packed, b),
         (unsigned long)__builtin_offsetof(struct Packed, c));
    line("Aligned16", (unsigned long)sizeof(struct Aligned16),
         (unsigned long)__builtin_offsetof(struct Aligned16, a),
         (unsigned long)__builtin_offsetof(struct Aligned16, b), 0UL);
    line("Nested", (unsigned long)sizeof(struct Nested),
         (unsigned long)__builtin_offsetof(struct Nested, p),
         (unsigned long)__builtin_offsetof(struct Nested, p.b),
         (unsigned long)__builtin_offsetof(struct Nested, d));
    line("PackedNested", (unsigned long)sizeof(struct PackedNested),
         (unsigned long)__builtin_offsetof(struct PackedNested, p),
         (unsigned long)__builtin_offsetof(struct PackedNested, p.b),
         (unsigned long)__builtin_offsetof(struct PackedNested, d));
    line("MemberAlign", (unsigned long)sizeof(struct MemberAlign),
         (unsigned long)__builtin_offsetof(struct MemberAlign, a),
         (unsigned long)__builtin_offsetof(struct MemberAlign, x),
         (unsigned long)__builtin_offsetof(struct MemberAlign, b));
    printf("UnionU size=%lu align=%lu\n",
           (unsigned long)sizeof(union U), (unsigned long)_Alignof(union U));
    return 0;
}
