void die_not_noreturn(void) { for (;;) { } }
int f(void) { die_not_noreturn(); }
int main(void) { return 0; }
