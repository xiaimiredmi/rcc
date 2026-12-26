/* rcc feature demo: goto/labels, function pointers, token ## paste, printf %f */
#include <stdio.h>

#define CAT(a, b) a##b
#define NUM(a, b) a##b

int add(int a, int b) { return a + b; }
int mul(int a, int b) { return a * b; }
int apply(int (*f)(int, int), int a, int b) { return f(a, b); }

int main(void) {
    int CAT(total, 1) = 0;
    int i = 0;

loop:
    if (i > 10) goto done;
    total1 += i;
    i++;
    goto loop;
done:
    printf("goto sum      = %d\n", total1);
    printf("paste 12##34  = %d\n", NUM(12, 34));

    int (*fp)(int, int) = add;
    printf("fnptr add(3,4)= %d\n", fp(3, 4));
    fp = &mul;
    printf("fnptr mul(3,4)= %d\n", fp(3, 4));
    printf("apply(add)    = %d\n", apply(add, 10, 20));

    printf("%%f  3.14159   = %f\n", 3.14159);
    printf("%%.2f         = %.2f\n", 2.0 / 3.0);
    return 0;
}
