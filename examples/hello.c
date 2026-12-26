#include <stdio.h>

/* A small demo: structs + pointers + recursion + strings */
typedef struct node {
    int value;
    struct node *next;
} node;

int fib(int n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }

int list_sum(node *h) {
    int s = 0;
    while (h) { s += h->value; h = h->next; }
    return s;
}

int main(void) {
    node c = {3, 0};
    node b = {2, &c};
    node a = {1, &b};

    printf("fib(10) = %d\n", fib(10));
    printf("list sum = %d\n", list_sum(&a));
    printf("sizeof(node) = %d\n", sizeof(node));
    return 0;
}
