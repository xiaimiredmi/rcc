/* LLP64 / LP64 data model for `long`.
 *
 * Windows targets are LLP64: long is 32-bit, long long and pointers are
 * 64-bit. All other 64-bit targets are LP64: long is 64-bit. This test pins
 * both the sizes and the observable behaviour of `long` arithmetic so a
 * regression in the data model shows up as a diff against a reference
 * compiler.
 */
#include <stdio.h>
#include <stddef.h>
#include <stdint.h>

#if defined(_WIN64) || defined(_WIN32)
#define EXPECTED_LONG 4
#else
#define EXPECTED_LONG 8
#endif

struct mixed {
    char c;
    long l;
    long long ll;
};

union wide {
    int i;
    long l;
};

int failures;

static void check(char *what, int got, int want)
{
    if (got != want) {
        printf("FAIL %s got %d want %d\n", what, got, want);
        failures++;
    }
}

int main(void)
{
    long lv = -28;
    long long llv = -28;
    long int alias = 7;
    unsigned long ul = 4294967295u;
    struct mixed m;
    union wide u;

    check("sizeof(long)", (int)sizeof(long), EXPECTED_LONG);
    check("sizeof(long int)", (int)sizeof(long int), EXPECTED_LONG);
    check("sizeof(unsigned long)", (int)sizeof(unsigned long), EXPECTED_LONG);
    check("sizeof(long long)", (int)sizeof(long long), 8);
    check("sizeof(size_t)", (int)sizeof(size_t), (int)sizeof(void *));
    check("sizeof(ptrdiff_t)", (int)sizeof(ptrdiff_t), (int)sizeof(void *));
    check("sizeof(intptr_t)", (int)sizeof(intptr_t), (int)sizeof(void *));
    check("sizeof(uintptr_t)", (int)sizeof(uintptr_t), (int)sizeof(void *));
    check("sizeof(int64_t)", (int)sizeof(int64_t), 8);
    check("alignof(long)", (int)_Alignof(long), EXPECTED_LONG);

    check("offset long", (int)((char *)&m.l - (char *)&m), EXPECTED_LONG);
    check("offset ll", (int)((char *)&m.ll - (char *)&m), EXPECTED_LONG * 2);
    check("union size", (int)sizeof(union wide), EXPECTED_LONG);

    printf("long %d\n", (int)sizeof(long));
    printf("long long %d\n", (int)sizeof(long long));
    printf("size_t %d\n", (int)sizeof(size_t));
    printf("offset l %d\n", (int)((char *)&m.l - (char *)&m));
    printf("union %d\n", (int)sizeof(union wide));

    printf("vals %ld %lld\n", lv, llv);
    printf("alias %ld\n", alias);
    printf("ulong %lu\n", ul);
    printf("div %ld %ld\n", lv / 3, lv % 3);
    printf("mul %ld\n", lv * 1000);
    printf("ptr %d\n", (int)sizeof(long *) == (int)sizeof(long) ? 1 : 0);
    m.l = -28;
    m.ll = -28;
    printf("member %ld %lld\n", m.l, m.ll);
    u.l = -5;
    printf("united %ld\n", u.l);

    return failures != 0;
}
