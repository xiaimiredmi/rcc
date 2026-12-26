#include <stdio.h>

struct point { int x; int y; };
struct rect { struct point tl; struct point br; };

int area(struct rect *r) {
    return (r->br.x - r->tl.x) * (r->br.y - r->tl.y);
}

int main(void) {
    struct point p;
    p.x = 3;
    p.y = 4;
    printf("%d %d\n", p.x, p.y);

    struct rect r;
    r.tl.x = 1; r.tl.y = 2;
    r.br.x = 10; r.br.y = 20;
    printf("area=%d\n", area(&r));

    struct point q = p;
    q.x = 100;
    printf("%d %d\n", p.x, q.x);

    struct point arr[3];
    int i;
    for (i = 0; i < 3; i++) { arr[i].x = i; arr[i].y = i * i; }
    printf("%d %d %d\n", arr[0].y, arr[1].y, arr[2].y);

    struct point *pp = &arr[1];
    printf("%d %d\n", pp->x, pp->y);
    pp++;
    printf("%d\n", pp->x);
    printf("%d\n", sizeof(struct rect));
    return 0;
}
