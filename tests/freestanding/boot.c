/* 裸机测试：不链接 libc，只依赖自己的 _start */
static int compute(int n) {
    int s = 0;
    int i;
    for (i = 1; i <= n; i++) s += i * i;
    return s;
}

int main(void) {
    return compute(4) % 251;   /* 30 */
}
