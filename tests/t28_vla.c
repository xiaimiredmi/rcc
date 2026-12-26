int printf(char *, ...);

static int sum(int n) {
  int a[n];
  int i;
  for (i = 0; i < n; i++) a[i] = i + 1;
  int t = 0;
  for (i = 0; i < n; i++) t += a[i];
  return t;
}

int main(void) {
  int n = 6;
  int a[n];
  int i;
  for (i = 0; i < n; i++) a[i] = i * i;
  printf("%d %d\n", a[0], a[5]);
  printf("%d\n", sum(10));
  printf("%d\n", sum(3));

  int m = 4;
  double d[m];
  for (i = 0; i < m; i++) d[i] = i * 0.5;
  printf("%.1f %.1f\n", d[1], d[3]);

  int p = 2;
  int q = 3;
  int b[p * q];
  for (i = 0; i < p * q; i++) b[i] = i;
  printf("%d %d\n", b[0], b[p * q - 1]);
  return 0;
}
