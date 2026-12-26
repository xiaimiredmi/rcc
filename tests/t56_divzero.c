/* t56: divide-by-zero trap. The driver is exercised by a dedicated runner in
 * tests/run_tests.py: each zero-division variant must exit 131 and write the
 * English diagnostic "rcc: division by zero" to stderr. It is not compared
 * against gcc, because gcc delivers SIGFPE (136) rather than the rcc 131. */
int main(void) {
    int a = 42;
    int b = 0;
    return a / b;
}
