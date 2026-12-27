/* floats: literals, arithmetic, comparison, casts, arrays, struct members, sqrt, fabs */
int printf(const char *fmt, ...);

double g = 2.5;
double tbl[4];

struct P {
    int id;
    double x;
};

int main(void) {
    int i;
    int k = 0;
    double s = 0.0;
    double t = 0.0;
    double r = 1.0;
    struct P p;

    p.id = 7;
    p.x = 3.25;
    for (i = 0; i < 4; i++) {
        tbl[i] = (double)i * 1.5;
        s = s + tbl[i];
    }
    for (i = 0; i < 10; i++) t = t + 0.1;

    if (g > 2.0) k = k + 1;
    if (g < 2.0) k = k + 2;
    if (t > 0.999) k = k + 10;
    if (t < 1.001) k = k + 20;
    if (t == 1.0) k = k + 40;

    for (i = 0; i < 20; i++) r = 0.5 * (r + 2.0 / r);

    printf("%d %d %d\n", (int)s, (int)(s / 4.0), p.id + (int)p.x);
    printf("%d %d\n", k, (int)(r * 1000));
    printf("%d %d\n", (int)(sqrt(2.0) * 1000), (int)(fabs(-3.75) * 4));
    return 0;
}
