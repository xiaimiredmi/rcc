int printf(const char *, ...);
struct P { int id; double x; };
double tbl[4];
int main(void) {
    int i;
    double s = 0.0;
    struct P p;
    p.id = 7;
    p.x = 3.25;
    for (i = 0; i < 4; i++) {
        tbl[i] = (double)i * 1.5;
        s = s + tbl[i];
    }
    double avg = s / 4.0;
    double t = 0.0;
    for (i = 0; i < 10; i++) t = t + 0.1;
    int ok = (t > 0.999) && (t < 1.001);
    printf("%d %d %d %d\n", (int)s, (int)avg, p.id + (int)p.x, ok);
    printf("%d\n", (int)(tbl[3] - tbl[2]) + (int)(-0.0 + 7.5));
    return 0;
}
