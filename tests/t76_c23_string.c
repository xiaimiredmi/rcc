#include <stdio.h>
#include <string.h>
#include <stdlib.h>
int main(void) {
    char *a = strdup("hello");
    char *b = strndup("hello world", 5);
    char buf[16];
    char *hit = (char *)memccpy(buf, "hello", 'l', 5);
    printf("%s %s %d\n", a, b, (int)(hit - buf));
    free(a);
    free(b);
    return 0;
}
