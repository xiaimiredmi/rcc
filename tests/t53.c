#include <stdio.h>
#include <stdlib.h>

int main(void) {
    FILE *fd;
    char a[50];

    printf("请输入要删除的文件：");
    scanf("%49s", a);

    fd = fopen(a, "r");
    if (fd != NULL) {
        fclose(fd);
        if (remove(a) == 0) {
            printf("删除成功\n");
        } else {
            printf("删除失败\n");
        }
    } else {
        printf("文件不存在，无法打开\n");
        return 1;
    }

    /* 再次验证：删除后该文件必须无法以读方式打开 */
    fd = fopen(a, "r");
    if (fd == NULL) {
        printf("验证：文件已不存在\n");
    } else {
        fclose(fd);
        printf("验证：文件还在，删除未生效\n");
    }

    return 0;
}
