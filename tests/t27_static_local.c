int printf(char *, ...);

static int counter(void) {
  static int n = 0;
  n = n + 1;
  return n;
}

static int fib(void) {
  static int a = 0;
  static int b = 1;
  int t = a + b;
  a = b;
  b = t;
  return a;
}

static const char *tag(void) {
  static char buf[8] = "rcc";
  return buf;
}

int main(void) {
  int i;
  for (i = 0; i < 4; i++) counter();
  printf("%d\n", counter());
  printf("%d\n", counter());
  for (i = 0; i < 7; i++) printf("%d ", fib());
  printf("\n");
  printf("%s\n", tag());
  {
    static int counter = 100;
    counter++;
    printf("%d\n", counter);
  }
  printf("%d\n", counter());
  return 0;
}
