#include <stdio.h>
#include <ctype.h>

int main(void)
{
    char *s = "rcc 1.4.13, C23\n";
    char buf[64];
    int i;
    int words = 0;
    int digits = 0;
    int upper = 0;

    for (i = 0; s[i] != 0; i++) buf[i] = (char)toupper(s[i]);
    buf[i] = 0;
    printf("%s", buf);

    for (i = 0; s[i] != 0; i++) {
        if (isdigit(s[i])) digits++;
        if (isupper(s[i])) upper++;
        if (isspace(s[i])) words++;
    }
    printf("digits=%d upper=%d space=%d\n", digits, upper, words);
    printf("lower=%c punct=%d print=%d alpha=%d\n", tolower('Q'), ispunct(','), isprint(' '), isalpha('z'));
    return 0;
}
