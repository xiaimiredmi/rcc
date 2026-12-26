#include <stdio.h>

int my_strlen(char *s) {
    int n = 0;
    while (*s) { n++; s++; }
    return n;
}

int my_strcmp(char *a, char *b) {
    while (*a && *a == *b) { a++; b++; }
    return *a - *b;
}

void my_strcpy(char *d, char *s) {
    while ((*d++ = *s++)) ;
}

int main(void) {
    char *s = "hello, world";
    printf("%d\n", my_strlen(s));
    printf("%d %d %d\n", my_strcmp("abc", "abd"), my_strcmp("abc", "abc"), my_strcmp("b", "a"));

    char buf[32];
    my_strcpy(buf, "copied");
    printf("%s %d\n", buf, my_strlen(buf));

    char local[6] = "abcde";
    local[0] = 'X';
    printf("%s\n", local);

    printf("%c %d\n", 'A', 'A');
    printf("%d %d\n", '\n', '\\');
    printf("%s\n", "concat" " works");
    return 0;
}
