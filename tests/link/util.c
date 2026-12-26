#include "util.h"

int g_calls = 0;

int square(int x) { g_calls++; return x * x; }
int cube(int x) { g_calls++; return x * x * x; }
