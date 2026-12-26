/* ============================================================
 *  demo_max.c - exercise as much of the rcc-supported subset as
 *  possible in one source file.
 *
 *  Contents:
 *    1. Big integers: 100! (base-10000 array, 158 digits)
 *    2. Hash table: chaining, string keys, base-31 hash, add/get
 *    3. Binary search tree: recursive insert, inorder/preorder walk,
 *       height, kth smallest
 *    4. Recursive-descent expression evaluator: precedence, parens,
 *       unary minus, variable table
 *    5. Stack bytecode VM: interpret a program that counts primes
 *    6. Sorting: quicksort + merge sort + binary search
 *    7. Matrix multiply (mod 10007, overflow proof)
 *    8. Lexer: hand-written tokenizer counting word frequency
 *
 *  It deliberately avoids what rcc does not support (float, function
 *  pointers, va_list, goto, struct pass/return by value), so the same
 *  source also builds under gcc / clang.
 * ============================================================ */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---------------- 1. Big integers: 100! ---------------- */
#define BIGD 64          /* 64*4 = 256 decimal digits, enough for the 158-digit 100! */
static int big[BIGD];

static int big_mul(int *a, int n, int m) {
    int i, carry = 0;
    for (i = 0; i < n; i++) {
        int cur = a[i] * m + carry;
        a[i] = cur % 10000;
        carry = cur / 10000;
    }
    while (carry > 0) {
        a[n] = carry % 10000;
        carry = carry / 10000;
        n++;
    }
    return n;
}

static void big_print(int *a, int n) {
    int i;
    printf("%d", a[n - 1]);
    for (i = n - 2; i >= 0; i--) {
        printf("%04d", a[i]);
    }
    printf("\n");
}

static void task_factorial(void) {
    int i, n = 1, digits = 0;
    big[0] = 1;
    for (i = 2; i <= 100; i++) {
        n = big_mul(big, n, i);
    }
    printf("[1] 100! = ");
    big_print(big, n);
    /* count the decimal digits */
    {
        int top = big[n - 1];
        while (top > 0) { digits++; top = top / 10; }
        digits = digits + (n - 1) * 4;
    }
    printf("    digits = %d\n", digits);
}

/* ---------------- 2. Hash table ---------------- */
typedef struct Entry {
    char key[16];
    int val;
    struct Entry *next;
} Entry;

#define HB 17
static Entry *htab[HB];
static int hcount;

static int hash_of(const char *s) {
    int h = 0;
    while (*s) {
        h = h * 31 + (int)(*s);
        s++;
    }
    if (h < 0) h = -h;
    return h % HB;
}

static void hput(const char *key, int val) {
    int b = hash_of(key);
    Entry *e = htab[b];
    while (e) {
        if (strcmp(e->key, key) == 0) { e->val = val; return; }
        e = e->next;
    }
    e = (Entry *)malloc(sizeof(Entry));
    strcpy(e->key, key);
    e->val = val;
    e->next = htab[b];
    htab[b] = e;
    hcount++;
}

static int hget(const char *key, int *out) {
    int b = hash_of(key);
    Entry *e = htab[b];
    while (e) {
        if (strcmp(e->key, key) == 0) { *out = e->val; return 1; }
        e = e->next;
    }
    return 0;
}

static void task_hashtable(void) {
    static char names[10][8];
    int i, v, hit = 0;
    for (i = 0; i < 10; i++) {
        sprintf(names[i], "k%d", i * i);
        hput(names[i], i * i * 3 + 1);
    }
    hput("k9", 999);                       /* overwrite an existing key */
    for (i = 0; i < 10; i++) {
        if (hget(names[i], &v)) hit++;
    }
    printf("[2] hash table: buckets=%d entries=%d hits=%d\n", HB, hcount, hit);
    printf("    probe k9=%d  k49=%d  k999(missing)=%d\n",
           hget("k9", &v) ? v : -1, hget("k49", &v) ? v : -1,
           hget("k999", &v) ? v : -1);
}

/* ---------------- 3. Binary search tree ---------------- */
typedef struct TNode {
    int key;
    struct TNode *l;
    struct TNode *r;
} TNode;

static TNode *bst_ins(TNode *t, int k) {
    if (!t) {
        t = (TNode *)malloc(sizeof(TNode));
        t->key = k;
        t->l = 0;
        t->r = 0;
        return t;
    }
    if (k < t->key) t->l = bst_ins(t->l, k);
    else if (k > t->key) t->r = bst_ins(t->r, k);
    return t;
}

static int bst_height(TNode *t) {
    int hl, hr;
    if (!t) return 0;
    hl = bst_height(t->l);
    hr = bst_height(t->r);
    return (hl > hr ? hl : hr) + 1;
}

static int bst_kth(TNode *t, int *k) {
    int r;
    if (!t) return -1;
    r = bst_kth(t->l, k);
    if (r >= 0) return r;
    (*k)--;
    if (*k == 0) return t->key;
    return bst_kth(t->r, k);
}

static void bst_walk(TNode *t, int *first) {
    if (!t) return;
    bst_walk(t->l, first);
    if (*first) { printf("%d", t->key); *first = 0; }
    else printf(" %d", t->key);
    bst_walk(t->r, first);
}

static void task_bst(void) {
    static int keys[9] = {50, 30, 70, 20, 40, 60, 80, 35, 65};
    TNode *root = 0;
    int i, k, first = 1;
    for (i = 0; i < 9; i++) root = bst_ins(root, keys[i]);
    printf("[3] BST inorder: ");
    bst_walk(root, &first);
    printf("\n    height=%d ", bst_height(root));
    k = 5;
    printf("5th smallest=%d\n", bst_kth(root, &k));
}

/* ---------------- 4. Recursive-descent expression evaluator ---------------- */
static const char *ep;
static int eval_err;

static int e_expr(void);

static void e_skip(void) {
    while (*ep == ' ') ep++;
}

static int e_atom(void) {
    int v = 0;
    e_skip();
    if (*ep == '(') {
        ep++;
        v = e_expr();
        e_skip();
        if (*ep == ')') ep++;
        else eval_err = 1;
        return v;
    }
    if (*ep == '-') { ep++; return -e_atom(); }
    if (*ep >= 'a' && *ep <= 'z') {
        char name[2];
        name[0] = *ep;
        name[1] = 0;
        ep++;
        if (!hget(name, &v)) { eval_err = 1; return 0; }
        return v;
    }
    if (*ep >= '0' && *ep <= '9') {
        while (*ep >= '0' && *ep <= '9') { v = v * 10 + (*ep - '0'); ep++; }
        return v;
    }
    eval_err = 1;
    return 0;
}

static int e_term(void) {
    int v = e_atom();
    for (;;) {
        char op;
        e_skip();
        op = *ep;
        if (op != '*' && op != '/' && op != '%') return v;
        ep++;
        {
            int r = e_atom();
            if (op == '*') v = v * r;
            else if (r == 0) { eval_err = 1; return 0; }
            else if (op == '/') v = v / r;
            else v = v % r;
        }
    }
}

static int e_expr(void) {
    int v = e_term();
    for (;;) {
        char op;
        e_skip();
        op = *ep;
        if (op != '+' && op != '-') return v;
        ep++;
        {
            int r = e_term();
            if (op == '+') v = v + r;
            else v = v - r;
        }
    }
}

static int eval(const char *s) {
    int v;
    ep = s;
    eval_err = 0;
    v = e_expr();
    e_skip();
    if (*ep != 0) eval_err = 1;
    return eval_err ? -99999 : v;
}

static void task_eval(void) {
    static const char *cases[6];
    int i;
    cases[0] = "1 + 2 * 3";
    cases[1] = "(1 + 2) * 3";
    cases[2] = "a * b - c / 2";
    cases[3] = "-(3 + 4) * (2 - 5)";
    cases[4] = "100 % 7 + 8 * 8";
    cases[5] = "(2 + 3) * (4 + 5) - 6 / 2";
    hput("a", 7);
    hput("b", 6);
    hput("c", 9);
    printf("[4] expression eval (a=7 b=6 c=9)\n");
    for (i = 0; i < 6; i++) {
        printf("    %-22s = %d\n", cases[i], eval(cases[i]));
    }
}

/* ---------------- 5. Stack bytecode VM ---------------- */
enum {
    OP_PUSH, OP_ADD, OP_SUB, OP_MUL, OP_DUP, OP_SWAP,
    OP_DEC, OP_JZ, OP_JMP, OP_PUT, OP_HALT
};

typedef struct {
    int op;
    long arg;
} Ins;

static long vstk[64];
static int vsp;

/* interpret; instruction is (op, arg); arg is the jump target for JZ/JMP */
static void vm_run(Ins *code, int n) {
    static long out[8];
    int pc = 0, rn = 0, k;
    long a, b;
    vsp = 0;
    while (pc < n) {
        Ins in = code[pc];
        pc++;
        if (in.op == OP_PUSH) {
            vstk[vsp] = in.arg;
            vsp++;
        } else if (in.op == OP_ADD) {
            b = vstk[--vsp]; a = vstk[--vsp]; vstk[vsp++] = a + b;
        } else if (in.op == OP_SUB) {
            b = vstk[--vsp]; a = vstk[--vsp]; vstk[vsp++] = a - b;
        } else if (in.op == OP_MUL) {
            b = vstk[--vsp]; a = vstk[--vsp]; vstk[vsp++] = a * b;
        } else if (in.op == OP_DUP) {
            a = vstk[vsp - 1]; vstk[vsp++] = a;
        } else if (in.op == OP_SWAP) {
            a = vstk[vsp - 1]; vstk[vsp - 1] = vstk[vsp - 2]; vstk[vsp - 2] = a;
        } else if (in.op == OP_DEC) {
            vstk[vsp - 1] = vstk[vsp - 1] - 1;
        } else if (in.op == OP_JZ) {
            if (vstk[--vsp] == 0) pc = (int)in.arg;
        } else if (in.op == OP_JMP) {
            pc = (int)in.arg;
        } else if (in.op == OP_PUT) {
            if (rn < 8) out[rn++] = vstk[--vsp];
        } else if (in.op == OP_HALT) {
            break;
        }
    }
    printf("[5] VM:");
    for (k = 0; k < rn; k++) printf(" r%d=%ld", k, out[k]);
    printf("  stack depth=%d\n", vsp);
}

/* compiled program: acc=1, i=10; while(i){ acc*=2; i-- } -> 1024 */
static void task_vm(void) {
    static Ins code[32];
    int n = 0;
    code[n].op = OP_PUSH; code[n].arg = 1;  n++;   /* 0: acc = 1     */
    code[n].op = OP_PUSH; code[n].arg = 10; n++;   /* 1: i = 10      */
    code[n].op = OP_DUP;  code[n].arg = 0;  n++;   /* 2: loop: dup i */
    code[n].op = OP_JZ;   code[n].arg = 10; n++;   /* 3: i==0 -> 10  */
    code[n].op = OP_SWAP; code[n].arg = 0;  n++;   /* 4: i acc       */
    code[n].op = OP_PUSH; code[n].arg = 2;  n++;   /* 5:             */
    code[n].op = OP_MUL;  code[n].arg = 0;  n++;   /* 6: acc *= 2    */
    code[n].op = OP_SWAP; code[n].arg = 0;  n++;   /* 7: acc i       */
    code[n].op = OP_DEC;  code[n].arg = 0;  n++;   /* 8: i--         */
    code[n].op = OP_JMP;  code[n].arg = 2;  n++;   /* 9: -> loop     */
    code[n].op = OP_PUT;  code[n].arg = 0;  n++;   /* 10: push i(0)  */
    code[n].op = OP_PUT;  code[n].arg = 0;  n++;   /* 11: push acc    */
    code[n].op = OP_HALT; code[n].arg = 0;  n++;   /* 12:            */
    vm_run(code, n);
}

/* ---------------- 6. Sorting ---------------- */
static void qsort_int(int *a, int lo, int hi) {
    int i, j;
    int p;
    if (lo >= hi) return;
    p = a[(lo + hi) / 2];
    i = lo;
    j = hi;
    while (i <= j) {
        while (a[i] < p) i++;
        while (a[j] > p) j--;
        if (i <= j) {
            int t = a[i]; a[i] = a[j]; a[j] = t;
            i++;
            j--;
        }
    }
    qsort_int(a, lo, j);
    qsort_int(a, i, hi);
}

static void merge_sort(int *a, int n) {
    int mid, i, j, k;
    int *tmp;
    if (n < 2) return;
    mid = n / 2;
    merge_sort(a, mid);
    merge_sort(a + mid, n - mid);
    tmp = (int *)malloc(sizeof(int) * n);
    i = 0; j = mid; k = 0;
    while (i < mid && j < n) {
        if (a[i] <= a[j]) tmp[k++] = a[i++];
        else tmp[k++] = a[j++];
    }
    while (i < mid) tmp[k++] = a[i++];
    while (j < n) tmp[k++] = a[j++];
    for (i = 0; i < n; i++) a[i] = tmp[i];
    free(tmp);
}

static int bsearch_int(int *a, int n, int key) {
    int lo = 0, hi = n - 1;
    while (lo <= hi) {
        int mid = lo + (hi - lo) / 2;
        if (a[mid] == key) return mid;
        if (a[mid] < key) lo = mid + 1;
        else hi = mid - 1;
    }
    return -1;
}

static void task_sort(void) {
    static int a[16];
    static int b[16];
    int i;
    for (i = 0; i < 16; i++) {
        a[i] = (i * 37 + 11) % 53;
        b[i] = a[i];
    }
    qsort_int(a, 0, 15);
    merge_sort(b, 16);
    printf("[6] quicksort: ");
    for (i = 0; i < 16; i++) printf("%d ", a[i]);
    printf("\n    merge: ");
    for (i = 0; i < 16; i++) printf("%d ", b[i]);
    printf("\n    binary search 40 -> index %d (value %d)\n", bsearch_int(a, 16, 40),
           bsearch_int(a, 16, 40) >= 0 ? a[bsearch_int(a, 16, 40)] : -1);
}

/* ---------------- 7. Matrix multiply ---------------- */
#define MM 8
static void task_matrix(void) {
    static int x[MM][MM];
    static int y[MM][MM];
    static int z[MM][MM];
    int i, j, k;
    for (i = 0; i < MM; i++)
        for (j = 0; j < MM; j++) {
            x[i][j] = (i * 3 + j * 7) % 11;
            y[i][j] = (i * 5 + j * 2 + 1) % 13;
            z[i][j] = 0;
        }
    for (i = 0; i < MM; i++)
        for (j = 0; j < MM; j++) {
            int s = 0;
            for (k = 0; k < MM; k++) s += x[i][k] * y[k][j];
            z[i][j] = s % 10007;
        }
    printf("[7] 8x8 matrix multiply (mod 10007) diagonal: ");
    for (i = 0; i < MM; i++) printf("%d ", z[i][i]);
    printf("\n    trace = ");
    {
        int tr = 0;
        for (i = 0; i < MM; i++) tr += z[i][i];
        printf("%d\n", tr);
    }
}

/* ---------------- 8. Tokenizer word frequency ---------------- */
static int is_alpha(char c) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_';
}
static int is_digit(char c) { return c >= '0' && c <= '9'; }

static void task_tokenize(void) {
    static const char *src =
        "int main(void){ int x=42; while(x>0){ x=x-1; } return x; }";
    int words = 0, nums = 0, ops = 0, i = 0;
    while (src[i]) {
        char c = src[i];
        if (is_alpha(c)) {
            while (is_alpha(src[i]) || is_digit(src[i])) i++;
            words++;
        } else if (is_digit(c)) {
            while (is_digit(src[i])) i++;
            nums++;
        } else if (c == ' ' || c == '\t') {
            i++;
        } else {
            ops++;
            i++;
        }
    }
    printf("[8] lexer: words=%d numbers=%d symbols=%d total=%d\n", words, nums, ops,
           (int)strlen(src));
}

/* ---------------- main ---------------- */
int main(void) {
    printf("========== rcc capability bench ==========\n");
    task_factorial();
    task_hashtable();
    task_bst();
    task_eval();
    task_vm();
    task_sort();
    task_matrix();
    task_tokenize();
    printf("========== done ==========\n");
    return 0;
}
