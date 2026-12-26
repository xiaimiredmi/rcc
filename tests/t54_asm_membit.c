/* t54: inline-asm bit-op / cmov / sbb / setcc cross-check vs gcc.
 *
 * Verified families (x86-64):
 *   Memory / immediate:
 *     bts  $bit, mem     (set bit)
 *     lock bts $bit, mem (atomic set bit)
 *     btr  $bit, mem     (clear bit)
 *     btc  $bit, mem
 *     orb / andb / xorb $imm, mem  (byte read-modify-write, +m)
 *   Register-register / ALU:
 *     bts / btr / btc %bit, %base  (reg-reg)
 *     sbb $0, %base                (old CF into register)
 *     cmovz / cmovnz %src, %dst    (conditional select)
 *     bt %bit, %base; setc %dst    (CF read-back into output)
 *
 * Numeric local labels (`1f`/`1b`), asm goto and jump templates are still
 * blocked on the explicit unsupported diagnostic path.
 */
#include <stdio.h>

static unsigned long v = 0;
static unsigned char  a = 0;
static unsigned char  m = 0xFF;
static unsigned char  q = 0;

static void t_bts(void)     { asm("bts $5, %0"    : "=m"(v)); }
static void t_lockbts(void)  { asm("lock bts $7, %0" : "=m"(v)); }
static void t_btr(void)     { asm("btr $5, %0"   : "=m"(v)); }
static void t_orb(void)      { asm("orb $3, %0"   : "=m"(a)); }
static void t_andb(void)    { asm("andb $0xF, %0" : "+m"(m)); }
static void t_xorb(void)    { asm("xorb $0x55, %0" : "+m"(m)); }
static void t_btc(void)     { asm("btc $2, %0"    : "=m"(q)); }

int main(void) {
    t_bts();
    printf("v=%lu\n", v);
    t_lockbts();
    printf("v=%lu\n", v);
    t_btr();
    printf("v=%lu\n", v);
    t_orb();
    printf("a=%u\n", a);
    t_andb();
    printf("m=0x%02x\n", m);
    t_xorb();
    printf("m=0x%02x\n", m);
    t_btc();
    printf("q=%u\n", q);
    t_btc();
    printf("q=%u\n", q);

    /* reg-reg bts */
    unsigned long rv = 0;
    unsigned long rb = 5;
    asm("bts %1, %0" : "+r"(rv) : "r"(rb));
    printf("rv=%lu\n", rv);

    /* reg-reg btr */
    unsigned long rw = 0x3ff;
    asm("btr %1, %0" : "+r"(rw) : "r"(rb));
    printf("rw=%lu\n", rw);

    /* reg-reg btc */
    unsigned long tw = 0;
    asm("btc %1, %0" : "+r"(tw) : "r"(rb));
    printf("tw=%lu\n", tw);

    /* sbb extracts the old carry flag */
    unsigned long sx = 7;
    asm("sbb $0, %0" : "=r"(sx) : "0"(sx));
    printf("sx=%lu\n", sx);

    /* cmovz not taken (aa nonzero) */
    unsigned long aa = 11, cc = 22, z = 0;
    asm("test %2, %2; cmovz %3, %0" : "=r"(z) : "0"(z), "r"(aa), "r"(cc));
    printf("z=%lu\n", z);

    /* cmovnz taken (aa nonzero) */
    unsigned long nn = 0;
    asm("test %2, %2; cmovnz %3, %0" : "=r"(nn) : "0"(nn), "r"(aa), "r"(cc));
    printf("nn=%lu\n", nn);

    /* bt + setc: bit set in base */
    unsigned long base = 16, bit2 = 4;
    unsigned char res = 0;
    asm("bt %2, %1; setc %0" : "=r"(res) : "r"(base), "r"(bit2));
    printf("res=%u\n", res);

    /* bt + setc: bit clear in base */
    base = 0;
    res = 0;
    asm("bt %2, %1; setc %0" : "=r"(res) : "r"(base), "r"(bit2));
    printf("res0=%u\n", res);
    return 0;
}
