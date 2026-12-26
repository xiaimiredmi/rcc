#include <stdio.h>
int main(void) {
    unsigned int u, x, o;
    int i1, i2;
    double d;
    int n1 = sscanf("42", "%u", &u);
    int n2 = sscanf("ff", "%x", &x);
    int n3 = sscanf("52", "%o", &o);
    int n4 = sscanf("0x1f", "%i", &i1);
    int n5 = sscanf("31", "%i", &i2);
    int n6 = sscanf("2.5e2", "%lf", &d);
    printf("%d %d %d %d %d %d\n", n1, n2, n3, n4, n5, n6);
    printf("%u %u %u %d %d %.1f\n", u, x, o, i1, i2, d);
    return 0;
}
