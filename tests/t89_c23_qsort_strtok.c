#include <stdio.h>
#include <string.h>
#include <stdlib.h>

int cmp_int(const void *a, const void *b) {
    int x = *(const int *)a;
    int y = *(const int *)b;
    return x - y;
}

int main(void) {
    char s[32] = "a,b,c";
    char *t1 = strtok(s, ",");
    char *t2 = strtok(0, ",");
    char *t3 = strtok(0, ",");
    printf("%s %s %s\n", t1, t2, t3);
    printf("%s %s\n", strerror(0), strerror(22));
    int arr[5] = {5, 2, 9, 1, 7};
    qsort(arr, 5, sizeof(int), cmp_int);
    printf("%d %d %d %d %d\n", arr[0], arr[1], arr[2], arr[3], arr[4]);
    int key = 7;
    int *found = (int *)bsearch(&key, arr, 5, sizeof(int), cmp_int);
    printf("%d\n", found ? *found : -1);
    return 0;
}
