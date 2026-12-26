int g(void) {
    int unused_var = 5;
    return 7;
}

int h(void) {
    int x = 3;
    return x;
}

int no_ret(void) {
    int y = 1;
    while (y) {
        y = 0;
    }
}
