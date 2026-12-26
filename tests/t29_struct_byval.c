int printf(char *, ...);

struct P { int x; int y; };
struct Big { long a; long b; long c; int d; };
struct Pair { double u; double v; };
struct One { char c; };

static int sum(struct P p) {
  p.x = 100;
  return p.x + p.y;
}

static struct P mk(int x, int y) {
  struct P p;
  p.x = x;
  p.y = y;
  return p;
}

static struct P addp(struct P a, struct P b) {
  struct P r;
  r.x = a.x + b.x;
  r.y = a.y + b.y;
  return r;
}

static long bigsum(struct Big b) { return b.a + b.b + b.c + b.d; }

static struct Big mkbig(long i) {
  struct Big b;
  b.a = i;
  b.b = i + 1;
  b.c = i + 2;
  b.d = 7;
  return b;
}

static double pairsum(struct Pair p) { return p.u + p.v; }

static struct Pair mkpair(double u, double v) {
  struct Pair p;
  p.u = u;
  p.v = v;
  return p;
}

static int oneval(struct One o) { return o.c; }

static struct One mkone(int c) {
  struct One o;
  o.c = (char)c;
  return o;
}

static struct P pick(int k) {
  struct P a = mk(1, 2);
  struct P b = mk(3, 4);
  if (k) return a;
  return b;
}

static int many(int a, int b, int c, int d, int e, int f, struct P g, int h) {
  return a + b + c + d + e + f + g.x + g.y + h;
}

int main(void) {
  struct P a;
  a.x = 3;
  a.y = 4;

  printf("%d %d\n", sum(a), a.x);
  printf("%d %d\n", mk(10, 20).x, mk(10, 20).y);

  struct P b = mk(10, 20);
  struct P c = addp(a, b);
  printf("%d %d\n", c.x, c.y);

  printf("%ld\n", bigsum(mkbig(1000)));

  struct Big z = mkbig(5);
  printf("%ld %ld %ld %d\n", z.a, z.b, z.c, z.d);

  printf("%d\n", sum(addp(mk(1, 2), mk(3, 4))));

  struct Pair p = mkpair(1.5, 2.25);
  printf("%.2f\n", pairsum(p));
  printf("%.2f\n", mkpair(0.5, 0.25).v);

  printf("%d\n", oneval(mkone(65)));

  struct P q = pick(1);
  struct P r = pick(0);
  printf("%d %d %d %d\n", q.x, q.y, r.x, r.y);

  printf("%d\n", many(1, 2, 3, 4, 5, 6, mk(7, 8), 9));

  struct P calls[2];
  calls[0] = mk(30, 40);
  calls[1] = addp(calls[0], a);
  printf("%d %d\n", calls[1].x, calls[1].y);

  struct P *ptr = &calls[0];
  struct P cp = *ptr;
  printf("%d %d\n", cp.x, cp.y);
  return 0;
}
