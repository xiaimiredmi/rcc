#include <stdio.h>
#include <string.h>
#include <stdlib.h>
int main(void) {
    char *s = "hello world";
    printf("%d %d %d\n", (int)(strchr(s, 'o') - s), (int)(strrchr(s, 'o') - s),
           (int)(strstr(s, "world") - s));
    char buf[16] = "ab";
    strncat(buf, "cdef", 2);
    printf("%s %d\n", buf, memchr("abc", 'b', 3) != 0);
    printf("%lu %lu %.1f\n", strtoul("255", 0, 10), strtoul("ff", 0, 16), atof("2.5"));
    printf("%.2f\n", strtod("3.14e0", 0));
    return 0;
}
