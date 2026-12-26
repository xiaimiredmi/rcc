int printf(char *, ...);

static double mix(double a, int b, double c) { return a * b + c; }
static double avg(double a, double b) { return (a + b) / 2.0; }
static double fact(int n) {
  double r = 1.0;
  int i;
  for (i = 2; i <= n; i++) r = r * i;
  return r;
}

int main(void) {
  double x = 1.25;
  double y = 2.5;
  printf("%.3f\n", mix(x, 3, y));
  printf("%.3f\n", avg(x, y));
  printf("%.0f\n", fact(6));
  printf("%d %.2f %d %.2f\n", 1, 0.5, 2, 1.5);

  double d = 10.0;
  d += 2.5;
  d -= 0.5;
  d *= 2.0;
  d /= 4.0;
  printf("%.2f\n", d);

  int i = (int)(d + 0.9);
  printf("%d\n", i);
  printf("%d\n", (int)-3.75);

  double arr[4];
  int k;
  for (k = 0; k < 4; k++) arr[k] = k / 2.0;
  printf("%.1f %.1f\n", arr[1], arr[3]);

  if (x < y && y > 0.0 && x != y) printf("cmp ok\n");
  printf("%.4f\n", 1.0 / 3.0);
  return 0;
}
