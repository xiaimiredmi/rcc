#include <stdio.h>
#include <stdlib.h>

typedef struct node {
    int value;
    struct node *next;
} node;

node *push(node *head, int v) {
    node *n = malloc(sizeof(node));
    n->value = v;
    n->next = head;
    return n;
}

int length(node *h) {
    int n = 0;
    while (h) { n++; h = h->next; }
    return n;
}

int sum(node *h) {
    int s = 0;
    while (h) { s += h->value; h = h->next; }
    return s;
}

node *reverse(node *h) {
    node *prev = 0;
    while (h) {
        node *nx = h->next;
        h->next = prev;
        prev = h;
        h = nx;
    }
    return prev;
}

int main(void) {
    node *head = 0;
    int i;
    for (i = 1; i <= 5; i++) head = push(head, i * i);
    printf("%d %d\n", length(head), sum(head));
    head = reverse(head);
    while (head) {
        printf("%d ", head->value);
        head = head->next;
    }
    printf("\n");
    return 0;
}
