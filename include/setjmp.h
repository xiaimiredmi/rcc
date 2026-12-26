#ifndef _RCC_SETJMP_H
#define _RCC_SETJMP_H

/* Per-backend saved state (callee-saved registers + SP + return address)
 * is laid out by the runtime; the buffer is sized to hold the widest backend.
 * The layout offset table:
 *   x86-64 SysV : rbx,rbp,r12,r13,r14,r15, rsp, retaddr
 *   i386 SysV   : ebx,ebp,esi,edi, esp, retaddr
 *   aarch64     : x19..x28, x29, x30, sp
 *   armv7 AAPCS : r4..r11, sp, lr
 *   win64       : rbx,rbp,rdi,rsi,r12,r13,r14,r15, rsp, retaddr
 *   win32 cdecl : ebx,ebp,esi,edi, esp, retaddr
 */
typedef long __rcc_jmp_buf[16];
typedef __rcc_jmp_buf jmp_buf;

/* setjmp returns 0 when returning originally; nonzero when resumed via longjmp. */
int setjmp(jmp_buf env);
void longjmp(jmp_buf env, int val);

#endif
