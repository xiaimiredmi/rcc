#include <stdio.h>
#include <string.h>

struct student {
    int ID;
    char name[16];
    int math;
    int English;
    int C;
};

int main(void) {
    struct student stu[5];
    int i;
    char line[64];
    for (i = 0; i < 5; i++) {
        scanf("%d %s %d %d %d", &stu[i].ID, stu[i].name,
              &stu[i].math, &stu[i].English, &stu[i].C);
    }
    FILE *f = fopen("stud", "w");
    for (i = 0; i < 5; i++) {
        printf("%d %s %d %d %d avg=%d\n", stu[i].ID, stu[i].name,
               stu[i].math, stu[i].English, stu[i].C,
               (stu[i].math + stu[i].English + stu[i].C) / 3);
        sprintf(line, "%d,%s,%d,%d,%d\n", stu[i].ID, stu[i].name,
                stu[i].math, stu[i].English, stu[i].C);
        if (f) fwrite(line, 1, strlen(line), f);
    }
    if (f) fclose(f);
    return 0;
}
