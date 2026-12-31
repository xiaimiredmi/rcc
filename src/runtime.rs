// Built-in runtime: crt0 (_start) + syscall wrappers + a minimal C library
// (printf / strings / memory).
// The point: no glibc, no external linker, yet a working executable.

use crate::a64;
use crate::assembler::{self, Object};
use crate::codegen::Codegen;
use crate::codegen_a64::CodegenA64;
use crate::parser::Parser;
use crate::preprocess::Preprocessor;
use crate::types::Abi;
use std::path::PathBuf;

/// Linux x86-64: entry point + syscalls + variadic shims
const CRT_SYSV: &str = r#"
.text
.globl _start
_start:
  xor %rbp, %rbp
  lea __rcc_tls_block_end(%rip), %rsi
  mov %rsi, (%rsi)
  movq $0, 8(%rsi)
  mov $0x1002, %edi
  mov $158, %eax
  syscall
  mov (%rsp), %rdi
  lea 8(%rsp), %rsi
  mov %rdi, %rax
  shl $3, %rax
  add $16, %rax
  add %rsp, %rax
  mov %rax, __rcc_environ(%rip)
  and $-16, %rsp
  call __rcc_stdio_setup
  call main
  mov %eax, %edi
  call exit
  hlt

.globl _exit
_exit:
  mov $60, %eax
  syscall
  hlt

.section .tdata,"awT",@progbits
.balign 4
__rcc_errno:
  .zero 4

.text
.globl __errno_location
__errno_location:
  mov %fs:0, %rax
  lea __rcc_errno@tpoff(%rax), %rax
  ret

.globl __sys_write
__sys_write:
  mov $1, %eax
  syscall
  ret

.globl __sys_open
__sys_open:
  mov $2, %eax
  mov $438, %edx
  syscall
  ret

.globl __sys_close
__sys_close:
  mov $3, %eax
  syscall
  ret

.globl __sys_write_fd
__sys_write_fd:
  mov $1, %eax
  syscall
  ret

.globl __sys_read
__sys_read:
  mov $0, %eax
  syscall
  ret

.globl __sys_brk
__sys_brk:
  mov $12, %eax
  syscall
  ret

.globl __sys_unlink
__sys_unlink:
  mov %rdi, %rsi
  mov $-100, %rdi
  mov $0, %rdx
  mov $263, %eax
  syscall
  ret

.globl __sys_rename
__sys_rename:
  mov %rsi, %r10
  mov %rdi, %rsi
  mov $-100, %rdi
  mov $-100, %rdx
  mov $264, %eax
  syscall
  ret

.globl __sys_time
__sys_time:
  mov $201, %eax
  syscall
  ret

.globl __sys_clock_gettime
__sys_clock_gettime:
  mov $228, %eax
  syscall
  ret

.globl __sys_lseek
__sys_lseek:
  mov $8, %eax
  syscall
  ret

.globl fprintf
fprintf:
  push %rbp
  mov %rsp, %rbp
  sub $128, %rsp
  movzbl %al, %r10d
  lea __rcc_fregs(%rip), %rax
  movsd %xmm0, (%rax)
  movsd %xmm1, 8(%rax)
  movsd %xmm2, 16(%rax)
  movsd %xmm3, 24(%rax)
  movsd %xmm4, 32(%rax)
  movsd %xmm5, 40(%rax)
  movsd %xmm6, 48(%rax)
  movsd %xmm7, 56(%rax)
  mov %r10d, __rcc_nfreg(%rip)
  mov %rdi, -64(%rbp)
  mov %rsi, -72(%rbp)
  mov %rdx, -48(%rbp)
  mov %rcx, -40(%rbp)
  mov %r8, -32(%rbp)
  mov %r9, -24(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $4, __rcc_nreg(%rip)
  movl $0, __rcc_fi0(%rip)
  lea 16(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  mov -64(%rbp), %rdi
  mov (%rdi), %rdi
  mov -72(%rbp), %rsi
  call __rcc_vfprintf2
  leave
  ret


.globl __rcc_vla
__rcc_vla:
  push %rbp
  mov %rsp, %rbp
  mov %rdi, %rax
  add $15, %rax
  and $-16, %rax
  sub %rax, %rsp
  mov %rsp, %rax
  leave
  ret

# setjmp(env in %rdi): save callee-saved regs, SP and return address; return 0
.globl setjmp
setjmp:
  mov %rbx, 0(%rdi)
  mov %rbp, 8(%rdi)
  mov %r12, 16(%rdi)
  mov %r13, 24(%rdi)
  mov %r14, 32(%rdi)
  mov %r15, 40(%rdi)
  mov %rsp, 48(%rdi)
  mov (%rsp), %rax
  mov %rax, 56(%rdi)
  xor %eax, %eax
  ret

# longjmp(env in %rdi, val in %rsi): restore state, return to saved setjmp.
# The stack slot the call pushed is scratch space for whoever runs next, so the
# return address is saved separately and pushed again here; the stack pointer
# ends up exactly where it stood after the setjmp call returned.
.globl longjmp
longjmp:
  mov 0(%rdi), %rbx
  mov 8(%rdi), %rbp
  mov 16(%rdi), %r12
  mov 24(%rdi), %r13
  mov 32(%rdi), %r14
  mov 40(%rdi), %r15
  mov %rsi, %rax
  test %rax, %rax
  jnz lj_done
  mov $1, %eax
lj_done:
  mov 48(%rdi), %r11
  mov 56(%rdi), %rdx
  lea 8(%r11), %rsp
  push %rdx
  ret
.globl printf
printf:
  push %rbp
  mov %rsp, %rbp
  sub $128, %rsp
  movzbl %al, %r10d
  lea __rcc_fregs(%rip), %rax
  movsd %xmm0, (%rax)
  movsd %xmm1, 8(%rax)
  movsd %xmm2, 16(%rax)
  movsd %xmm3, 24(%rax)
  movsd %xmm4, 32(%rax)
  movsd %xmm5, 40(%rax)
  movsd %xmm6, 48(%rax)
  movsd %xmm7, 56(%rax)
  mov %r10d, __rcc_nfreg(%rip)
  mov %rsi, -48(%rbp)
  mov %rdx, -40(%rbp)
  mov %rcx, -32(%rbp)
  mov %r8, -24(%rbp)
  mov %r9, -16(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $5, __rcc_nreg(%rip)
  lea 16(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  call __rcc_vprintf2
  leave
  ret

.globl sprintf
sprintf:
  push %rbp
  mov %rsp, %rbp
  sub $128, %rsp
  movzbl %al, %r10d
  lea __rcc_fregs(%rip), %rax
  movsd %xmm0, (%rax)
  movsd %xmm1, 8(%rax)
  movsd %xmm2, 16(%rax)
  movsd %xmm3, 24(%rax)
  movsd %xmm4, 32(%rax)
  movsd %xmm5, 40(%rax)
  movsd %xmm6, 48(%rax)
  movsd %xmm7, 56(%rax)
  mov %r10d, __rcc_nfreg(%rip)
  mov %rdi, -64(%rbp)
  mov %rsi, -72(%rbp)
  mov %rdx, -48(%rbp)
  mov %rcx, -40(%rbp)
  mov %r8, -32(%rbp)
  mov %r9, -24(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $4, __rcc_nreg(%rip)
  lea 16(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  mov -64(%rbp), %rdi
  mov $2000000000, %esi
  mov -72(%rbp), %rdx
  call __rcc_format2
  leave
  ret

.globl snprintf
snprintf:
  push %rbp
  mov %rsp, %rbp
  sub $128, %rsp
  movzbl %al, %r10d
  lea __rcc_fregs(%rip), %rax
  movsd %xmm0, (%rax)
  movsd %xmm1, 8(%rax)
  movsd %xmm2, 16(%rax)
  movsd %xmm3, 24(%rax)
  movsd %xmm4, 32(%rax)
  movsd %xmm5, 40(%rax)
  movsd %xmm6, 48(%rax)
  movsd %xmm7, 56(%rax)
  mov %r10d, __rcc_nfreg(%rip)
  mov %rdi, -64(%rbp)
  mov %rsi, -72(%rbp)
  mov %rdx, -80(%rbp)
  mov %rcx, -48(%rbp)
  mov %r8, -40(%rbp)
  mov %r9, -32(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $3, __rcc_nreg(%rip)
  lea 16(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  mov -64(%rbp), %rdi
  mov -72(%rbp), %esi
  mov -80(%rbp), %rdx
  call __rcc_format2
  leave
  ret

.globl scanf
scanf:
  push %rbp
  mov %rsp, %rbp
  sub $128, %rsp
  mov %rsi, -48(%rbp)
  mov %rdx, -40(%rbp)
  mov %rcx, -32(%rbp)
  mov %r8, -24(%rbp)
  mov %r9, -16(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $5, __rcc_nreg(%rip)
  lea 16(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  movl $0, __rcc_scan_mode(%rip)
  mov $0, __rcc_scan_src(%rip)
  call __rcc_vscan
  leave
  ret

.globl sscanf
sscanf:
  push %rbp
  mov %rsp, %rbp
  sub $128, %rsp
  mov %rdx, -48(%rbp)
  mov %rcx, -40(%rbp)
  mov %r8, -32(%rbp)
  mov %r9, -24(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $4, __rcc_nreg(%rip)
  lea 16(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  movl $1, __rcc_scan_mode(%rip)
  mov %rdi, __rcc_scan_src(%rip)
  mov %rsi, %rdi
  call __rcc_vscan
  leave
  ret

.globl fscanf
fscanf:
  push %rbp
  mov %rsp, %rbp
  sub $128, %rsp
  mov %rdx, -48(%rbp)
  mov %rcx, -40(%rbp)
  mov %r8, -32(%rbp)
  mov %r9, -24(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $4, __rcc_nreg(%rip)
  lea 16(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  movl $2, __rcc_scan_mode(%rip)
  mov %rdi, __rcc_scan_src(%rip)
  mov %rsi, %rdi
  call __rcc_vscan
  leave
  ret
"#;

/// macOS x86-64: identical instructions to SysV, only the syscall numbers
/// change to the BSD set
/// (write=0x2000004 read=0x2000003 exit=0x2000001; no brk, so the built-in
/// malloc uses a static heap)
fn crt_macho_x64() -> String {
    CRT_SYSV
        .replace("  mov $60, %eax\n  syscall", "  mov $0x2000001, %eax\n  syscall")
        .replace("  mov $1, %eax\n  syscall", "  mov $0x2000004, %eax\n  syscall")
        .replace("  mov $0, %eax\n  syscall", "  mov $0x2000003, %eax\n  syscall")
        .replace("  mov $12, %eax\n  syscall", "  xor %eax, %eax")
}

/// Windows x86-64: entry point + kernel32 WriteFile/ExitProcess via the IAT
const CRT_WIN: &str = r#"
.text
.globl mainCRTStartup
mainCRTStartup:
  sub $56, %rsp
  call *__imp_GetCommandLineA(%rip)
  mov %rax, %rcx
  call __rcc_build_args
  call __rcc_stdio_setup
  mov __rcc_argc(%rip), %ecx
  mov __rcc_argv(%rip), %rdx
  call main
  mov %eax, %ecx
  call exit
  hlt

.globl _exit
_exit:
  mov %ecx, %ebx
  sub $40, %rsp
  call __rcc_flush
  mov %ebx, %ecx
  call *__imp_ExitProcess(%rip)
  hlt

.globl setjmp
setjmp:
  mov %rbx, 0(%rcx)
  mov %rbp, 8(%rcx)
  mov %rdi, 16(%rcx)
  mov %rsi, 24(%rcx)
  mov %r12, 32(%rcx)
  mov %r13, 40(%rcx)
  mov %r14, 48(%rcx)
  mov %r15, 56(%rcx)
  mov %rsp, 64(%rcx)
  mov (%rsp), %rax
  mov %rax, 72(%rcx)
  xor %eax, %eax
  ret

.globl longjmp
longjmp:
  mov 0(%rcx), %rbx
  mov 8(%rcx), %rbp
  mov 16(%rcx), %rdi
  mov 24(%rcx), %rsi
  mov 32(%rcx), %r12
  mov 40(%rcx), %r13
  mov 48(%rcx), %r14
  mov 56(%rcx), %r15
  mov 64(%rcx), %r11
  mov 72(%rcx), %r10
  mov %rdx, %rax
  test %rax, %rax
  jnz .L.wlj_nonzero
  mov $1, %eax
.L.wlj_nonzero:
  lea 8(%r11), %rsp
  push %r10
  ret

.globl __rcc_flush
__rcc_flush:
  sub $40, %rsp
  mov $-11, %ecx
  call *__imp_GetStdHandle(%rip)
  mov %rax, %rcx
  call *__imp_FlushFileBuffers(%rip)
  mov $1, %ecx
  call *__imp_Sleep(%rip)
  add $40, %rsp
  ret

.globl __rcc_CreateFileA
__rcc_CreateFileA:
  jmp *__imp_CreateFileA(%rip)

.globl __rcc_CloseHandle
__rcc_CloseHandle:
  jmp *__imp_CloseHandle(%rip)

.globl __rcc_WriteFile
__rcc_WriteFile:
  jmp *__imp_WriteFile(%rip)

.globl __rcc_ReadFile
__rcc_ReadFile:
  jmp *__imp_ReadFile(%rip)

.globl __rcc_GetStdHandle
__rcc_GetStdHandle:
  jmp *__imp_GetStdHandle(%rip)

.globl __rcc_DeleteFileA
__rcc_DeleteFileA:
  jmp *__imp_DeleteFileA(%rip)

.globl __rcc_MoveFileA
__rcc_MoveFileA:
  jmp *__imp_MoveFileA(%rip)

.globl __rcc_SetFilePointer
__rcc_SetFilePointer:
  jmp *__imp_SetFilePointer(%rip)

.globl __rcc_GetLastError
__rcc_GetLastError:
  jmp *__imp_GetLastError(%rip)

.globl __rcc_GetTickCount64
__rcc_GetTickCount64:
  jmp *__imp_GetTickCount64(%rip)

.globl __rcc_GetEnvironmentStringsA
__rcc_GetEnvironmentStringsA:
  jmp *__imp_GetEnvironmentStringsA(%rip)

.globl __sys_write
__sys_write:
  push %rbp
  mov %rsp, %rbp
  sub $64, %rsp
  mov %rcx, -8(%rbp)
  mov %rdx, -16(%rbp)
  mov %r8, -24(%rbp)
  mov $-11, %ecx
  call *__imp_GetStdHandle(%rip)
  mov %rax, %rcx
  mov -16(%rbp), %rdx
  mov -24(%rbp), %r8
  lea -40(%rbp), %r9
  movq $0, 32(%rsp)
  call *__imp_WriteFile(%rip)
  mov -40(%rbp), %rax
  leave
  ret

.globl __rcc_vla
__rcc_vla:
  push %rbp
  mov %rsp, %rbp
  mov %rcx, %rax
  add $15, %rax
  and $-16, %rax
  sub %rax, %rsp
  mov %rsp, %rax
  leave
  ret

.globl printf
printf:
  push %rbp
  mov %rsp, %rbp
  sub $128, %rsp
  movzbl %al, %r10d
  lea __rcc_fregs(%rip), %rax
  movsd %xmm0, (%rax)
  movsd %xmm1, 8(%rax)
  movsd %xmm2, 16(%rax)
  movsd %xmm3, 24(%rax)
  movsd %xmm4, 32(%rax)
  movsd %xmm5, 40(%rax)
  movsd %xmm6, 48(%rax)
  movsd %xmm7, 56(%rax)
  mov %r10d, __rcc_nfreg(%rip)
  mov %rdx, -48(%rbp)
  mov %r8, -40(%rbp)
  mov %r9, -32(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $3, __rcc_nreg(%rip)
  movl $1, __rcc_fi0(%rip)
  movl $1, __rcc_rbase(%rip)
  lea 48(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  call __rcc_vprintf2
  leave
  ret

.globl fprintf
fprintf:
  push %rbp
  mov %rsp, %rbp
  sub $96, %rsp
  movzbl %al, %r10d
  lea __rcc_fregs(%rip), %rax
  movsd %xmm0, (%rax)
  movsd %xmm1, 8(%rax)
  movsd %xmm2, 16(%rax)
  movsd %xmm3, 24(%rax)
  movsd %xmm4, 32(%rax)
  movsd %xmm5, 40(%rax)
  movsd %xmm6, 48(%rax)
  movsd %xmm7, 56(%rax)
  mov %r10d, __rcc_nfreg(%rip)
  mov %rcx, -8(%rbp)
  mov %rdx, -16(%rbp)
  mov %r8, -48(%rbp)
  mov %r9, -40(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $2, __rcc_nreg(%rip)
  movl $2, __rcc_fi0(%rip)
  movl $2, __rcc_rbase(%rip)
  lea 48(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  mov -8(%rbp), %rax
  mov (%rax), %rcx
  mov -16(%rbp), %rdx
  call __rcc_vfprintf2
  leave
  ret

.globl sprintf
sprintf:
  push %rbp
  mov %rsp, %rbp
  sub $96, %rsp
  movzbl %al, %r10d
  lea __rcc_fregs(%rip), %rax
  movsd %xmm0, (%rax)
  movsd %xmm1, 8(%rax)
  movsd %xmm2, 16(%rax)
  movsd %xmm3, 24(%rax)
  movsd %xmm4, 32(%rax)
  movsd %xmm5, 40(%rax)
  movsd %xmm6, 48(%rax)
  movsd %xmm7, 56(%rax)
  mov %r10d, __rcc_nfreg(%rip)
  mov %rcx, -8(%rbp)
  mov %rdx, -16(%rbp)
  mov %r8, -48(%rbp)
  mov %r9, -40(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $2, __rcc_nreg(%rip)
  movl $2, __rcc_fi0(%rip)
  movl $2, __rcc_rbase(%rip)
  lea 48(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  mov -8(%rbp), %rcx
  mov $2000000000, %edx
  mov -16(%rbp), %r8
  call __rcc_format2
  leave
  ret

.globl snprintf
snprintf:
  push %rbp
  mov %rsp, %rbp
  sub $96, %rsp
  movzbl %al, %r10d
  lea __rcc_fregs(%rip), %rax
  movsd %xmm0, (%rax)
  movsd %xmm1, 8(%rax)
  movsd %xmm2, 16(%rax)
  movsd %xmm3, 24(%rax)
  movsd %xmm4, 32(%rax)
  movsd %xmm5, 40(%rax)
  movsd %xmm6, 48(%rax)
  movsd %xmm7, 56(%rax)
  mov %r10d, __rcc_nfreg(%rip)
  mov %rcx, -8(%rbp)
  mov %rdx, -16(%rbp)
  mov %r8, -24(%rbp)
  mov %r9, -48(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $1, __rcc_nreg(%rip)
  movl $3, __rcc_fi0(%rip)
  movl $3, __rcc_rbase(%rip)
  lea 48(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  mov -8(%rbp), %rcx
  mov -16(%rbp), %edx
  mov -24(%rbp), %r8
  call __rcc_format2
  leave
  ret

.globl scanf
scanf:
  push %rbp
  mov %rsp, %rbp
  sub $96, %rsp
  mov %rdx, -48(%rbp)
  mov %r8, -40(%rbp)
  mov %r9, -32(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $3, __rcc_nreg(%rip)
  # vscan counts scanned pointers from 0 (fmt is not counted), so the
  # register/stack bases must be 0 here; the printf-style rbase=1 would
  # otherwise index regs[-1] and fault on the first pointer.
  movl $0, __rcc_fi0(%rip)
  movl $0, __rcc_rbase(%rip)
  lea 48(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  movl $0, __rcc_scan_mode(%rip)
  mov $0, __rcc_scan_src(%rip)
  call __rcc_vscan
  leave
  ret

.globl sscanf
sscanf:
  push %rbp
  mov %rsp, %rbp
  sub $96, %rsp
  mov %r8, -48(%rbp)
  mov %r9, -40(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $2, __rcc_nreg(%rip)
  movl $0, __rcc_fi0(%rip)
  movl $0, __rcc_rbase(%rip)
  lea 48(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  movl $1, __rcc_scan_mode(%rip)
  mov %rcx, __rcc_scan_src(%rip)
  mov %rdx, %rcx
  call __rcc_vscan
  leave
  ret

.globl fscanf
fscanf:
  push %rbp
  mov %rsp, %rbp
  sub $96, %rsp
  mov %r8, -48(%rbp)
  mov %r9, -40(%rbp)
  lea -48(%rbp), %rax
  mov %rax, __rcc_regs(%rip)
  movl $2, __rcc_nreg(%rip)
  movl $0, __rcc_fi0(%rip)
  movl $0, __rcc_rbase(%rip)
  lea 48(%rbp), %rax
  mov %rax, __rcc_stk(%rip)
  movl $2, __rcc_scan_mode(%rip)
  mov %rcx, __rcc_scan_src(%rip)
  mov %rdx, %rcx
  call __rcc_vscan
  leave
  ret

# A va_list on Win64 is a flat walk over eight-byte slots. Pointing the
# formatter at it makes the v* entry points work without another copy: the
# first four slots double as the register home area and the rest is the stack.
.globl vprintf
vprintf:
  push %rbp
  mov %rsp, %rbp
  sub $16, %rsp
  mov %rdx, -8(%rbp)
  movsd (%rdx), %xmm0
  movsd 8(%rdx), %xmm1
  movsd 16(%rdx), %xmm2
  movsd 24(%rdx), %xmm3
  lea __rcc_fregs(%rip), %rax
  movsd %xmm0, (%rax)
  movsd %xmm1, 8(%rax)
  movsd %xmm2, 16(%rax)
  movsd %xmm3, 24(%rax)
  mov %rdx, __rcc_regs(%rip)
  movl $4, __rcc_nreg(%rip)
  movl $0, __rcc_rbase(%rip)
  movl $0, __rcc_fi0(%rip)
  lea 32(%rdx), %rax
  mov %rax, __rcc_stk(%rip)
  call __rcc_vprintf2
  leave
  ret

.globl vfprintf
vfprintf:
  push %rbp
  mov %rsp, %rbp
  sub $16, %rsp
  mov %r8, -8(%rbp)
  movsd (%r8), %xmm0
  movsd 8(%r8), %xmm1
  movsd 16(%r8), %xmm2
  movsd 24(%r8), %xmm3
  lea __rcc_fregs(%rip), %rax
  movsd %xmm0, (%rax)
  movsd %xmm1, 8(%rax)
  movsd %xmm2, 16(%rax)
  movsd %xmm3, 24(%rax)
  mov %r8, __rcc_regs(%rip)
  movl $4, __rcc_nreg(%rip)
  movl $0, __rcc_rbase(%rip)
  movl $0, __rcc_fi0(%rip)
  lea 32(%r8), %rax
  mov %rax, __rcc_stk(%rip)
  mov (%rcx), %rcx
  call __rcc_vfprintf2
  leave
  ret

.globl vsprintf
vsprintf:
  push %rbp
  mov %rsp, %rbp
  sub $32, %rsp
  mov %rcx, -8(%rbp)
  mov %rdx, -16(%rbp)
  mov %r8, -24(%rbp)
  movsd (%r8), %xmm0
  movsd 8(%r8), %xmm1
  movsd 16(%r8), %xmm2
  movsd 24(%r8), %xmm3
  lea __rcc_fregs(%rip), %rax
  movsd %xmm0, (%rax)
  movsd %xmm1, 8(%rax)
  movsd %xmm2, 16(%rax)
  movsd %xmm3, 24(%rax)
  mov %r8, __rcc_regs(%rip)
  movl $4, __rcc_nreg(%rip)
  movl $0, __rcc_rbase(%rip)
  movl $0, __rcc_fi0(%rip)
  lea 32(%r8), %rax
  mov %rax, __rcc_stk(%rip)
  mov -8(%rbp), %rcx
  mov $2000000000, %edx
  mov -16(%rbp), %r8
  call __rcc_format2
  leave
  ret

.globl vsnprintf
vsnprintf:
  push %rbp
  mov %rsp, %rbp
  sub $32, %rsp
  mov %rcx, -8(%rbp)
  mov %rdx, -16(%rbp)
  mov %r8, -24(%rbp)
  mov %r9, -32(%rbp)
  movsd (%r9), %xmm0
  movsd 8(%r9), %xmm1
  movsd 16(%r9), %xmm2
  movsd 24(%r9), %xmm3
  lea __rcc_fregs(%rip), %rax
  movsd %xmm0, (%rax)
  movsd %xmm1, 8(%rax)
  movsd %xmm2, 16(%rax)
  movsd %xmm3, 24(%rax)
  mov %r9, __rcc_regs(%rip)
  movl $4, __rcc_nreg(%rip)
  movl $0, __rcc_rbase(%rip)
  movl $0, __rcc_fi0(%rip)
  lea 32(%r9), %rax
  mov %rax, __rcc_stk(%rip)
  mov -8(%rbp), %rcx
  mov -16(%rbp), %edx
  mov -24(%rbp), %r8
  call __rcc_format2
  leave
  ret

.globl vsscanf
vsscanf:
  push %rbp
  mov %rsp, %rbp
  sub $16, %rsp
  mov %rcx, -8(%rbp)
  mov %rdx, -16(%rbp)
  mov %r8, __rcc_regs(%rip)
  movl $4, __rcc_nreg(%rip)
  movl $0, __rcc_rbase(%rip)
  movl $0, __rcc_fi0(%rip)
  lea 32(%r8), %rax
  mov %rax, __rcc_stk(%rip)
  movl $1, __rcc_scan_mode(%rip)
  mov -8(%rbp), %rax
  mov %rax, __rcc_scan_src(%rip)
  mov -16(%rbp), %rcx
  call __rcc_vscan
  leave
  ret

.globl vfscanf
vfscanf:
  push %rbp
  mov %rsp, %rbp
  sub $16, %rsp
  mov %rcx, -8(%rbp)
  mov %rdx, -16(%rbp)
  mov %r8, __rcc_regs(%rip)
  movl $4, __rcc_nreg(%rip)
  movl $0, __rcc_rbase(%rip)
  movl $0, __rcc_fi0(%rip)
  lea 32(%r8), %rax
  mov %rax, __rcc_stk(%rip)
  movl $2, __rcc_scan_mode(%rip)
  mov -8(%rbp), %rax
  mov %rax, __rcc_scan_src(%rip)
  mov -16(%rbp), %rcx
  call __rcc_vscan
  leave
  ret
"#;
const LIBC: &str = r#"
/* errno storage. The SysV startup code owns a thread-local cell and hands out
   its address, so every thread keeps its own copy there. The other targets do
   not have thread-local storage yet, so they share one cell for the process.
   Either way `errno` is an lvalue, as <errno.h> promises. */
#ifdef __RCC_ERRNO_TLS__
int *__errno_location(void);
#else
static int __rcc_errno_cell;
int *__errno_location(void) {
    return &__rcc_errno_cell;
}
#endif
#define __rcc_errno_store (*__errno_location())
typedef struct _RCC_FILE FILE;
int __sys_write(int fd, char *buf, long n);
long __sys_brk(long addr);
char *malloc(long n);
void free(char *p);
long __sys_time(void *t);
long __sys_clock_gettime(long clk_id, void *ts);
long __sys_lseek(long fd, long off, int whence);
int __rcc_vfprintf2(long fd, char *fmt);
struct timespec { long long tv_sec; long long tv_nsec; };
struct tm {
    int tm_sec; int tm_min; int tm_hour; int tm_mday; int tm_mon;
    int tm_year; int tm_wday; int tm_yday; int tm_isdst;
};
typedef struct { int quot; int rem; } div_t;
typedef struct { long long quot; long long rem; } ldiv_t;
typedef struct { long long quot; long long rem; } lldiv_t;
void _exit(int code);
void __rcc_divzero(void);
int __rcc_format2(char *buf, int cap, char *fmt);
int __rcc_vprintf2(char *fmt);
int __rcc_vscan(char *fmt);
long __rcc_stdout_fd = 1;
static long __rcc_write_fd(long fd, char *buf, long n);
long *__rcc_regs;
int __rcc_nreg;
int __rcc_rbase;
long *__rcc_stk;
// environment pointer captured by _start (x86-64 SysV); other backends leave 0
char **__rcc_environ;
// Win32/Win64 command line split into argv before main is entered
int __rcc_argc;
char **__rcc_argv;
char __rcc_argline[8192];
char *__rcc_argslot[260];
void __rcc_build_args(char *cmd) {
    char *p;
    char *w;
    int n;
    if (cmd == 0) {
        __rcc_argc = 0;
        __rcc_argv = __rcc_argslot;
        __rcc_argslot[0] = 0;
        return;
    }
    p = cmd;
    w = __rcc_argline;
    while (*p && w < __rcc_argline + 8000) {
        *w = *p;
        w = w + 1;
        p = p + 1;
    }
    *w = 0;
    p = __rcc_argline;
    n = 0;
    while (*p && n < 255) {
        while (*p == ' ' || *p == '\t') p = p + 1;
        if (*p == 0) break;
        if (*p == '"') {
            p = p + 1;
            __rcc_argslot[n] = p;
            while (*p && *p != '"') p = p + 1;
        } else {
            __rcc_argslot[n] = p;
            while (*p && *p != ' ' && *p != '\t') p = p + 1;
        }
        if (*p) {
            *p = 0;
            p = p + 1;
        }
        n = n + 1;
    }
    __rcc_argslot[n] = 0;
    __rcc_argc = n;
    __rcc_argv = __rcc_argslot;
}
// scanf source: 0 = stdin, 1 = memory string, 2 = FILE*
int __rcc_scan_mode;
char *__rcc_scan_src;
// On Win64 the floating point register index equals the argument position,
// so fixed arguments such as fmt consume the low numbers
int __rcc_fi0;
#ifdef __RCC_FLOAT__
// xmm0..xmm7 saved by variadic calls (this is where %f reads from)
double __rcc_fregs[8];
int __rcc_nfreg;
#endif

#ifdef __RCC_I386__
static long __rcci_i(void);
static double __rcci_d(void);
#endif

char __rcc_outbuf[8192];

static long __sl(char *s) {
    long n = 0;
    while (s[n]) n = n + 1;
    return n;
}

static int __put(char *buf, int cap, int pos, char c) {
    if (pos < cap - 1) buf[pos] = c;
    return pos + 1;
}

static int __puts2(char *buf, int cap, int pos, char *s) {
    while (*s) {
        pos = __put(buf, cap, pos, *s);
        s = s + 1;
    }
    return pos;
}

static int __pad(char *buf, int cap, int pos, int n, char c) {
    while (n > 0) {
        pos = __put(buf, cap, pos, c);
        n = n - 1;
    }
    return pos;
}

static int __hexdig(long d, int upper) {
    if (d < 10) return 48 + (int)d;
    if (upper) return 55 + (int)d;
    return 87 + (int)d;
}

static int __fmt_udec(char *buf, int cap, int pos, unsigned long v, int w, int zf, int lj) {
    // Unsigned decimal: the value is printed as a bit pattern, so magnitudes
    // above the signed range stay positive instead of wrapping to "-"
    char tmp[32];
    int n = 0;
    int total = 0;
    int i = 0;
    if (v == 0) {
        tmp[0] = 48;
        n = 1;
    }
    while (v > 0) {
        tmp[n] = (char)(48 + (int)(v % 10));
        n = n + 1;
        v = v / 10;
    }
    total = n;
    if (w > total && !lj) pos = __pad(buf, cap, pos, w - total, zf ? '0' : ' ');
    i = n - 1;
    while (i >= 0) {
        pos = __put(buf, cap, pos, tmp[i]);
        i = i - 1;
    }
    if (w > total && lj) pos = __pad(buf, cap, pos, w - total, ' ');
    return pos;
}

static int __fmt_dec(char *buf, int cap, int pos, long v, int w, int zf, int lj, int plus) {
    char tmp[32];
    unsigned long u;
    int n = 0;
    int neg = 0;
    int total;
    int i = 0;
    u = (unsigned long)v;
    if (v < 0) {
        neg = 1;
        // Negate in unsigned arithmetic so the most negative value does not
        // overflow and collapse to an empty digit string
        u = (unsigned long)0 - u;
    }
    if (u == 0) {
        tmp[0] = 48;
        n = 1;
    }
    while (u > 0) {
        tmp[n] = (char)(48 + (int)(u % 10));
        n = n + 1;
        u = u / 10;
    }
    total = n + ((neg || plus) ? 1 : 0);
    if (w > total && !lj && !zf) pos = __pad(buf, cap, pos, w - total, ' ');
    if (neg) pos = __put(buf, cap, pos, '-');
    else if (plus) pos = __put(buf, cap, pos, '+');
    if (w > total && !lj && zf) pos = __pad(buf, cap, pos, w - total, '0');
    i = n - 1;
    while (i >= 0) {
        pos = __put(buf, cap, pos, tmp[i]);
        i = i - 1;
    }
    if (w > total && lj) pos = __pad(buf, cap, pos, w - total, ' ');
    return pos;
}

static int __fmt_hex(char *buf, int cap, int pos, long v, int upper, int w, int lj, int zf, int alt) {
    char tmp[24];
    int n = 0;
    int i = 0;
    int pre = 0;
    long v0 = v;
    if (v < 0) {
        for (i = 0; i < 16; i = i + 1) {
            tmp[n] = (char)__hexdig(v & 15, upper);
            n = n + 1;
            v = v >> 4;
        }
    } else if (v == 0) {
        tmp[0] = 48;
        n = 1;
    } else {
        while (v != 0) {
            tmp[n] = (char)__hexdig(v & 15, upper);
            n = n + 1;
            v = v >> 4;
        }
    }
    if (alt && v0 != 0) pre = 2;
    if (w > n + pre && !lj && !zf) pos = __pad(buf, cap, pos, w - n - pre, ' ');
    if (pre) {
        pos = __put(buf, cap, pos, '0');
        pos = __put(buf, cap, pos, upper ? 'X' : 'x');
    }
    if (w > n + pre && !lj && zf) pos = __pad(buf, cap, pos, w - n - pre, '0');
    i = n - 1;
    while (i >= 0) {
        pos = __put(buf, cap, pos, tmp[i]);
        i = i - 1;
    }
    if (w > n + pre && lj) pos = __pad(buf, cap, pos, w - n - pre, ' ');
    return pos;
}

static int __fmt_oct(char *buf, int cap, int pos, long v, int w, int lj, int alt) {
    char tmp[32];
    int n = 0;
    int i = 0;
    long v0 = v;
    if (v == 0) {
        tmp[0] = 48;
        n = 1;
    }
    while (v != 0) {
        tmp[n] = (char)(48 + (int)(v & 7));
        n = n + 1;
        v = v >> 3;
        if (n >= 22) break;
    }
    if (alt && v0 != 0) {
        pos = __put(buf, cap, pos, '0');
    }
    if (w > n && !lj) pos = __pad(buf, cap, pos, w - n, '0');
    i = n - 1;
    while (i >= 0) {
        pos = __put(buf, cap, pos, tmp[i]);
        i = i - 1;
    }
    if (w > n && lj) pos = __pad(buf, cap, pos, w - n, ' ');
    return pos;
}

// The floating point conversions of the formatter (%e/%f/%g) are only compiled
// in when the translation units actually ask for one: they are the largest part
// of the runtime and a program that only prints integers should not carry them.
#ifdef __RCC_PF_FLOAT__
static void __rcc_argd(int i, double *out) {
#ifdef __RCC_I386__
    // cdecl: doubles sit in the stack argument area, eight bytes each
    *out = __rcci_d();
    i = i;
#elif defined(__RCC_WIN64__)
    // On Win64 i is the argument position; positions 0..3 live in xmm0..3 and
    // everything beyond that is passed on the stack, one slot per argument
    if (i < 4) *out = __rcc_fregs[i];
    else *out = ((double *)__rcc_stk)[i - 4];
#else
    if (i < __rcc_nfreg && i < 8) *out = __rcc_fregs[i];
    else *out = 0.0;
#endif
}

// Scientific notation output: %e / %.2e. Normalize to [1,10), round to prec
// fractional digits, then emit d.ddde±xx.
static int __fmt_exp(char *buf, int cap, int pos, double *pv, int prec, int w, int zf, int lj, int upper, int plus) {
    double v = *pv;
    char tmp[96];
    char fd[20];
    int neg = 0;
    int exp = 0;
    int i = 0;
    int n = 0;
    int k;
    int total;
    char sg = 0;
    double s;
    double m;
    long long r;
    long long fr;
    if (v < 0.0) {
        neg = 1;
        v = -v;
    }
    if (prec > 17) prec = 17;
    if (prec < 0) prec = 0;
    if (v == 0.0) {
        tmp[i] = '0';
        i = i + 1;
        if (prec > 0) {
            tmp[i] = '.';
            i = i + 1;
            for (k = 0; k < prec; k = k + 1) {
                tmp[i] = '0';
                i = i + 1;
            }
        }
        tmp[i] = upper ? 'E' : 'e';
        i = i + 1;
        tmp[i] = '+';
        i = i + 1;
        tmp[i] = '0';
        i = i + 1;
        tmp[i] = '0';
        i = i + 1;
    } else {
        while (v >= 10.0) {
            v = v / 10.0;
            exp = exp + 1;
        }
        while (v < 1.0) {
            v = v * 10.0;
            exp = exp - 1;
        }
        s = 1.0;
        for (k = 0; k < prec; k = k + 1) s = s * 10.0;
        m = v * s + 0.5;
        r = (long long)m;
        if (r >= (long long)(10.0 * s)) {
            r = r / 10;
            exp = exp + 1;
        }
        tmp[i] = (char)(48 + (int)(r / (long long)s));
        i = i + 1;
        if (prec > 0) {
            tmp[i] = '.';
            i = i + 1;
            fr = r % (long long)s;
            for (k = prec - 1; k >= 0; k = k - 1) {
                fd[k] = (char)(48 + (int)(fr % 10));
                fr = fr / 10;
            }
            for (k = 0; k < prec; k = k + 1) {
                tmp[i] = fd[k];
                i = i + 1;
            }
        }
        tmp[i] = upper ? 'E' : 'e';
        i = i + 1;
        if (exp < 0) {
            tmp[i] = '-';
            i = i + 1;
            exp = -exp;
        } else {
            tmp[i] = '+';
            i = i + 1;
        }
        if (exp >= 100) {
            tmp[i] = (char)(48 + exp / 100);
            i = i + 1;
        }
        tmp[i] = (char)(48 + (exp / 10) % 10);
        i = i + 1;
        tmp[i] = (char)(48 + exp % 10);
        i = i + 1;
    }
    n = i;
    if (neg) sg = '-';
    else if (plus) sg = '+';
    total = n + (sg ? 1 : 0);
    if (w > total && !lj && !zf) pos = __pad(buf, cap, pos, w - total, ' ');
    if (sg) pos = __put(buf, cap, pos, sg);
    if (w > total && !lj && zf) pos = __pad(buf, cap, pos, w - total, '0');
    for (k = 0; k < n; k = k + 1) {
        pos = __put(buf, cap, pos, tmp[k]);
    }
    if (w > total && lj) pos = __pad(buf, cap, pos, w - total, ' ');
    return pos;
}

// Fixed point output: %f / %.2f. Round to prec digits first, then split into
// integer and fraction parts
static int __fmt_fixed(char *buf, int cap, int pos, double *pv, int prec, int w, int zf, int lj) {
    // The whole value is rendered from the double without ever scaling it:
    // scaling by 10^prec overflows the integer path for large magnitudes.
    // Integer digits come from repeated subtraction of exact powers of ten,
    // then the fraction is pulled out one digit at a time and rounded at the
    // end, so the result is correct for the full 64-bit range.
    double v = *pv;
    char tmp[420];
    char dig[340];
    char fd[20];
    int n = 0;
    int i = 0;
    int j;
    int neg = 0;
    int nd = 0;
    int roundup = 0;
    double rem;
    double p;
    if (v < 0.0) {
        neg = 1;
        v = -v;
    }
    if (prec > 17) prec = 17;
    if (prec < 0) prec = 0;
    // Powers of ten stay exact in a double only up to 1e22, so the walk below
    // covers magnitudes up to that. Larger values print 17 significant digits
    // followed by zeros: a double carries no more precision than that, and the
    // exact decimal expansion of 1e300 would need big-integer arithmetic.
    if (v > 1e22) {
        double a = v;
        int e10 = 0;
        while (a >= 10.0) {
            a = a / 10.0;
            e10 = e10 + 1;
        }
        nd = 0;
        for (j = 0; j < 17; j = j + 1) {
            int d = (int)a;
            if (d < 0) d = 0;
            if (d > 9) d = 9;
            dig[nd] = (char)(48 + d);
            nd = nd + 1;
            a = (a - (double)d) * 10.0;
        }
        while (nd < e10 + 1) {
            dig[nd] = '0';
            nd = nd + 1;
        }
        for (j = 0; j < prec; j = j + 1) fd[j] = '0';
        rem = 0.0;
    } else {
        rem = v;
        p = 1.0;
        while (p * 10.0 <= rem) p = p * 10.0;
        while (p >= 1.0) {
            int d = 0;
            while (rem >= p && d < 9) {
                rem = rem - p;
                d = d + 1;
            }
            dig[nd] = (char)(48 + d);
            nd = nd + 1;
            p = p / 10.0;
        }
        for (j = 0; j < prec; j++) {
            int d;
            rem = rem * 10.0;
            d = (int)rem;
            fd[j] = (char)(48 + d);
            rem = rem - (double)d;
        }
    }
    if (rem > 0.5) {
        roundup = 1;
    } else if (rem == 0.5) {
        // Round half to even, matching glibc
        int last = 0;
        if (prec > 0) last = fd[prec - 1] - 48;
        else last = dig[nd - 1] - 48;
        if ((last % 2) != 0) roundup = 1;
    }
    if (roundup) {
        int carry = 1;
        int k = prec - 1;
        while (k >= 0 && carry) {
            int d = fd[k] - 48 + 1;
            if (d >= 10) {
                fd[k] = '0';
            } else {
                fd[k] = (char)(48 + d);
                carry = 0;
            }
            k = k - 1;
        }
        k = nd - 1;
        while (k >= 0 && carry) {
            int d = dig[k] - 48 + 1;
            if (d >= 10) {
                dig[k] = '0';
            } else {
                dig[k] = (char)(48 + d);
                carry = 0;
            }
            k = k - 1;
        }
        if (carry) {
            int m = nd;
            while (m > 0) {
                dig[m] = dig[m - 1];
                m = m - 1;
            }
            dig[0] = '1';
            nd = nd + 1;
        }
    }
    j = prec - 1;
    while (j >= 0) {
        tmp[i] = fd[j];
        i = i + 1;
        j = j - 1;
    }
    if (prec > 0) {
        tmp[i] = '.';
        i = i + 1;
    }
    j = nd - 1;
    while (j >= 0) {
        tmp[i] = dig[j];
        i = i + 1;
        j = j - 1;
    }
    if (neg) {
        tmp[i] = '-';
        i = i + 1;
    }
    n = i;
    if (w > n && !lj) pos = __pad(buf, cap, pos, w - n, zf ? '0' : ' ');
    i = n - 1;
    while (i >= 0) {
        pos = __put(buf, cap, pos, tmp[i]);
        i = i - 1;
    }
    if (w > n && lj) pos = __pad(buf, cap, pos, w - n, ' ');
    return pos;
}

// %g / %G: shortest of %e and %f, with trailing zeros stripped unless '#'
// is given. prec is the number of significant digits (default 6, 0 means 1).
// In the %f branch the value is < 10^prec <= 10^17, so the scaled integer
// never overflows a long long.
static int __fmt_g(char *buf, int cap, int pos, double *pv, int prec, int w, int zf, int lj, int upper, int plus, int alt) {
    double v = *pv;
    double a;
    double rem;
    double p;
    int exp = 0;
    int P;
    int use_exp;
    int nfrac;
    int ipart;
    char tmp[96];
    char fd[20];
    char idig[24];
    int neg = 0;
    int i = 0;
    int n;
    int k;
    int kk;
    int nd;
    int roundup;
    int carry;
    int d;
    int last;
    char sg = 0;
    int total;

    P = (prec == 0) ? 1 : prec;
    if (P > 17) P = 17;
    if (v < 0.0) {
        neg = 1;
        v = -v;
    }
    a = v;
    if (a != 0.0) {
        while (a >= 10.0) {
            a = a / 10.0;
            exp = exp + 1;
        }
        while (a < 1.0) {
            a = a * 10.0;
            exp = exp - 1;
        }
    }
    use_exp = (exp < -4 || exp >= P) ? 1 : 0;
    nfrac = use_exp ? (P - 1) : (P - 1 - exp);
    if (nfrac > 17) nfrac = 17;
    if (nfrac < 0) nfrac = 0;

    if (use_exp) {
        // Render the normalized mantissa a in [1,10) digit by digit (no 64-bit
        // integer math, so this also works on the ILP32 backends).
        ipart = (int)a;
        rem = a - (double)ipart;
        for (k = 0; k < nfrac + 1; k = k + 1) {
            rem = rem * 10.0;
            d = (int)rem;
            fd[k] = (char)(48 + d);
            rem = rem - (double)d;
        }
        roundup = (fd[nfrac] >= '5') ? 1 : 0;
        if (roundup) {
            carry = 1;
            kk = nfrac - 1;
            while (kk >= 0 && carry) {
                d = fd[kk] - 48 + 1;
                if (d >= 10) {
                    fd[kk] = '0';
                } else {
                    fd[kk] = (char)(48 + d);
                    carry = 0;
                }
                kk = kk - 1;
            }
            if (carry) {
                ipart = ipart + 1;
                if (ipart >= 10) {
                    ipart = 1;
                    exp = exp + 1;
                }
            }
        }
        tmp[0] = (char)(48 + ipart);
        i = 1;
        if (nfrac > 0) {
            tmp[i] = '.';
            i = i + 1;
            for (k = 0; k < nfrac; k = k + 1) {
                tmp[i] = fd[k];
                i = i + 1;
            }
        }
        if (!alt) {
            while (i > 0 && tmp[i - 1] == '0') i = i - 1;
            if (i > 0 && tmp[i - 1] == '.') i = i - 1;
        }
        tmp[i] = upper ? 'E' : 'e';
        i = i + 1;
        if (exp < 0) {
            tmp[i] = '-';
            i = i + 1;
            exp = -exp;
        } else {
            tmp[i] = '+';
            i = i + 1;
        }
        if (exp >= 100) {
            tmp[i] = (char)(48 + exp / 100);
            i = i + 1;
        }
        tmp[i] = (char)(48 + (exp / 10) % 10);
        i = i + 1;
        tmp[i] = (char)(48 + exp % 10);
        i = i + 1;
    } else {
        // Fixed-point branch: integer digits via exact power-of-ten walk,
        // then the fraction one digit at a time, then round (half to even).
        nd = 0;
        p = 1.0;
        while (p * 10.0 <= v) p = p * 10.0;
        while (p >= 1.0) {
            d = 0;
            while (v >= p && d < 9) {
                v = v - p;
                d = d + 1;
            }
            idig[nd] = (char)(48 + d);
            nd = nd + 1;
            p = p / 10.0;
        }
        for (k = 0; k < nfrac; k = k + 1) {
            v = v * 10.0;
            d = (int)v;
            fd[k] = (char)(48 + d);
            v = v - (double)d;
        }
        if (v > 0.5) {
            roundup = 1;
        } else if (v == 0.5) {
            last = (nfrac > 0) ? (fd[nfrac - 1] - 48) : (idig[nd - 1] - 48);
            roundup = (last % 2 != 0) ? 1 : 0;
        } else {
            roundup = 0;
        }
        if (roundup) {
            carry = 1;
            kk = nfrac - 1;
            while (kk >= 0 && carry) {
                d = fd[kk] - 48 + 1;
                if (d >= 10) {
                    fd[kk] = '0';
                } else {
                    fd[kk] = (char)(48 + d);
                    carry = 0;
                }
                kk = kk - 1;
            }
            kk = nd - 1;
            while (kk >= 0 && carry) {
                d = idig[kk] - 48 + 1;
                if (d >= 10) {
                    idig[kk] = '0';
                } else {
                    idig[kk] = (char)(48 + d);
                    carry = 0;
                }
                kk = kk - 1;
            }
            if (carry) {
                for (kk = nd; kk > 0; kk = kk - 1) idig[kk] = idig[kk - 1];
                idig[0] = '1';
                nd = nd + 1;
            }
        }
        i = 0;
        for (k = 0; k < nd; k = k + 1) {
            tmp[i] = idig[k];
            i = i + 1;
        }
        if (nfrac > 0) {
            tmp[i] = '.';
            i = i + 1;
            for (k = 0; k < nfrac; k = k + 1) {
                tmp[i] = fd[k];
                i = i + 1;
            }
        }
        if (!alt) {
            while (i > 0 && tmp[i - 1] == '0') i = i - 1;
            if (i > 0 && tmp[i - 1] == '.') i = i - 1;
        }
    }

    n = i;
    if (neg) sg = '-';
    else if (plus) sg = '+';
    total = n + (sg ? 1 : 0);
    if (w > total && !lj && !zf) pos = __pad(buf, cap, pos, w - total, ' ');
    if (sg) pos = __put(buf, cap, pos, sg);
    if (w > total && !lj && zf) pos = __pad(buf, cap, pos, w - total, '0');
    for (k = 0; k < n; k = k + 1) {
        pos = __put(buf, cap, pos, tmp[k]);
    }
    if (w > total && lj) pos = __pad(buf, cap, pos, w - total, ' ');
    return pos;
}
#endif

#ifdef __RCC_I386__
// A byte cursor over the stack argument area: integers take four bytes,
// doubles take eight, and both are consumed strictly in source order
static char *__rcci_p;

static long __rcci_i(void) {
    long v;
    char *p;
    p = __rcci_p;
    v = *(long *)p;
    __rcci_p = p + 4;
    return v;
}

static double __rcci_d(void) {
    double v;
    char *p;
    p = __rcci_p;
    v = *(double *)p;
    __rcci_p = p + 8;
    return v;
}
#endif

static long __rcc_arg(int i) {
#ifdef __RCC_I386__
    i = i;
    return __rcci_i();
#else
    if (i < __rcc_nreg) return __rcc_regs[i];
    return __rcc_stk[i - __rcc_nreg];
#endif
}

// Win64: integers and floats share one argument position counter, and the
// position number equals the register number
// The saved integer registers and the stack arguments are two separate
// cursors: a wide argument passed by value always goes to memory, while a later
// integer still arrives in a register.
#if !defined(__RCC_I386__) && !defined(__RCC_WIN64__)
static int __rcc_gp_cur;
static int __rcc_stk_cur;

static long __rcc_argnext(void) {
    if (__rcc_gp_cur < __rcc_nreg) return __rcc_regs[__rcc_gp_cur++];
    return __rcc_stk[__rcc_stk_cur++];
}

// The two slots of a by-value wide argument sit next to each other on the
// stack, the 80-bit value at the lower address.
static long *__rcc_argmem(void) {
    long *p = __rcc_stk + __rcc_stk_cur;
    __rcc_stk_cur += 2;
    return p;
}
#endif

static long __rcc_argp(int i) {
    if (i - __rcc_rbase < __rcc_nreg) return __rcc_regs[i - __rcc_rbase];
    return __rcc_stk[i - __rcc_rbase - __rcc_nreg];
}

int __rcc_format2(char *buf, int cap, char *fmt) {
    int pos = 0;
    int ai = 0;
    int fi = 0;
    fi = __rcc_fi0;
#if !defined(__RCC_I386__) && !defined(__RCC_WIN64__)
    __rcc_gp_cur = 0;
    __rcc_stk_cur = 0;
#endif
#ifdef __RCC_I386__
    __rcci_p = (char *)__rcc_stk;
#endif
#ifdef __RCC_WIN64__
    // On Win64 arguments are fetched by the unified position number
    int pi = __rcc_fi0;
#endif
    int lng = 0;
    int lcount = 0;
    int w = 0;
    int zf = 0;
    int lj = 0;
    int plus = 0;
    int alt = 0;
    int prec = 0;
    int has_prec = 0;
    int slen = 0;
    int tmpn = 0;
    char c = 0;
    char conv = 0;
    long v = 0;
    char *sp = 0;

    while (*fmt) {
        c = *fmt;
        if (c != 37) {
            pos = __put(buf, cap, pos, c);
            fmt = fmt + 1;
            continue;
        }
        fmt = fmt + 1;
        if (*fmt == 37) {
            pos = __put(buf, cap, pos, '%');
            fmt = fmt + 1;
            continue;
        }
        lng = 0;
        lcount = 0;
        w = 0;
        zf = 0;
        lj = 0;
        plus = 0;
        alt = 0;
        prec = 0;
        has_prec = 0;
        while (*fmt == '-' || *fmt == '+' || *fmt == ' ' || *fmt == '#') {
            if (*fmt == '-') lj = 1;
            if (*fmt == '+') plus = 1;
            if (*fmt == '#') alt = 1;
            fmt = fmt + 1;
        }
        if (*fmt == '0') {
            zf = 1;
            fmt = fmt + 1;
        }
        while (*fmt >= 48 && *fmt <= 57) {
            w = w * 10 + (int)(*fmt) - 48;
            fmt = fmt + 1;
        }
        if (*fmt == '.') {
            has_prec = 1;
            fmt = fmt + 1;
            while (*fmt >= 48 && *fmt <= 57) {
                prec = prec * 10 + (int)(*fmt) - 48;
                fmt = fmt + 1;
            }
        }
        while (*fmt == 'l') {
            lng = 1;
            lcount = lcount + 1;
            fmt = fmt + 1;
        }
        if (*fmt == 'L') {
            lng = 2;
            fmt = fmt + 1;
        }
        while (*fmt == 'h' || *fmt == 'z') fmt = fmt + 1;
        conv = *fmt;
        if (conv == 0) break;
        fmt = fmt + 1;

#ifdef __RCC_PF_FLOAT__
        // Float conversion: the argument comes from the saved xmm area and does
        // not consume an integer argument slot
        if (conv == 'f' || conv == 'F' || conv == 'e' || conv == 'E' || conv == 'g' || conv == 'G') {
            double dv = 0.0;
            if (lng == 2) {
                /* A long double argument arrives by value in two 16-byte slots
                   and is narrowed to double for the conversion. */
#ifdef __RCC_I386__
                dv = __rcci_d();
#else
#ifdef __RCC_WIN64__
                __rcc_argd(pi, &dv);
                pi = pi + 1;
#else
                {
                    long double *lp;
                    lp = __rcc_argmem();
                    dv = (double)*lp;
                }
#endif
#endif
            } else {
#ifdef __RCC_WIN64__
            __rcc_argd(pi, &dv);
            pi = pi + 1;
#else
            __rcc_argd(fi, &dv);
            fi = fi + 1;
#endif
            }
            if (!has_prec) prec = 6;
            if (conv == 'e' || conv == 'E') {
                pos = __fmt_exp(buf, cap, pos, &dv, prec, w, zf, lj, conv == 'E', plus);
            } else if (conv == 'g' || conv == 'G') {
                pos = __fmt_g(buf, cap, pos, &dv, prec, w, zf, lj, conv == 'G', plus, alt);
            } else {
                pos = __fmt_fixed(buf, cap, pos, &dv, prec, w, zf, lj);
            }
            continue;
        }
#endif

#ifdef __RCC_WIN64__
        v = __rcc_argp(pi);
        pi = pi + 1;
#elif defined(__RCC_I386__)
        v = __rcc_arg(ai);
        ai = ai + 1;
#else
        v = __rcc_argnext();
#endif

        // Without the l modifier treat it as 32-bit, matching C int semantics
#if defined(__RCC_LONG32__) || defined(__RCC_WIN64__) || defined(__RCC_I386__) || defined(__RCC_ILP32__)
        /* `long` is 32 bits on these targets as well, but the argument slot is
           fetched as a full 64-bit word, so the declared width has to be
           clamped here instead of trusting the upper half. */
        if (lcount == 1 && conv != 'p' && conv != 's' && conv != 'c') {
            v = v & 4294967295;
            if ((conv == 'd' || conv == 'i') && v >= 2147483648) v = v - 4294967296;
        }
#endif
#ifndef __RCC_ILP32__
        if (!lng && conv != 'p' && conv != 's' && conv != 'c') {
            if (conv == 'd' || conv == 'i') v = (v << 32) >> 32;
            else v = v & 4294967295;
        }
#endif

        if (conv == 'd' || conv == 'i') {
            pos = __fmt_dec(buf, cap, pos, v, w, zf, lj, plus);
        } else if (conv == 'u') {
            pos = __fmt_udec(buf, cap, pos, v, w, zf, lj);
        } else if (conv == 'x') {
            pos = __fmt_hex(buf, cap, pos, v, 0, w, lj, zf, alt);
        } else if (conv == 'X') {
            pos = __fmt_hex(buf, cap, pos, v, 1, w, lj, zf, alt);
        } else if (conv == 'p') {
#if defined(__RCC_WIN__)
            pos = __fmt_hex(buf, cap, pos, v, 1, 16, 0, 1, 0);
#else
            if (v == 0) {
                pos = __puts2(buf, cap, pos, "(nil)");
            } else {
                pos = __puts2(buf, cap, pos, "0x");
                pos = __fmt_hex(buf, cap, pos, v, 0, 0, 0, 0, 0);
            }
#endif
        } else if (conv == 'o') {
            pos = __fmt_oct(buf, cap, pos, v, w, lj, alt);
        } else if (conv == 'c') {
            if (w > 1 && !lj) pos = __pad(buf, cap, pos, w - 1, ' ');
            pos = __put(buf, cap, pos, (char)v);
            if (w > 1 && lj) pos = __pad(buf, cap, pos, w - 1, ' ');
        } else if (conv == 's') {
            sp = (char *)v;
            if (sp == 0) sp = "(null)";
            slen = (int)__sl(sp);
            if (has_prec && prec < slen) slen = prec;
            if (w > slen && !lj) pos = __pad(buf, cap, pos, w - slen, ' ');
            tmpn = 0;
            while (tmpn < slen) {
                pos = __put(buf, cap, pos, sp[tmpn]);
                tmpn = tmpn + 1;
            }
            if (w > slen && lj) pos = __pad(buf, cap, pos, w - slen, ' ');
        } else {
            pos = __put(buf, cap, pos, '%');
            pos = __put(buf, cap, pos, conv);
        }
        lng = lng;
    }
    if (pos < cap) buf[pos] = 0;
    return pos;
}

int __rcc_vprintf2(char *fmt) {
    int n = __rcc_format2(__rcc_outbuf, 8192, fmt);
    if (n > 8191) n = 8191;
    __rcc_write_fd(__rcc_stdout_fd, __rcc_outbuf, n);
    return n;
}

int putchar(int c) {
    char b[8];
    b[0] = (char)c;
    __rcc_write_fd(__rcc_stdout_fd, b, 1);
    return c;
}

int puts(char *s) {
    long n = __sl(s);
    __rcc_write_fd(__rcc_stdout_fd, s, n);
    __rcc_write_fd(__rcc_stdout_fd, "\n", 1);
    return 0;
}

long strlen(char *s) {
    return __sl(s);
}

int strcmp(char *a, char *b) {
    while (*a && *a == *b) {
        a = a + 1;
        b = b + 1;
    }
    return (int)(*a) - (int)(*b);
}

int strncmp(char *a, char *b, long n) {
    long i = 0;
    while (i < n && a[i] && a[i] == b[i]) i = i + 1;
    if (i >= n) return 0;
    return (int)a[i] - (int)b[i];
}

char *strcpy(char *d, char *s) {
    char *r = d;
    while (*s) {
        *d = *s;
        d = d + 1;
        s = s + 1;
    }
    *d = 0;
    return r;
}

char *strncpy(char *d, char *s, long n) {
    char *r = d;
    long i = 0;
    while (i < n && s[i]) {
        d[i] = s[i];
        i = i + 1;
    }
    while (i < n) {
        d[i] = 0;
        i = i + 1;
    }
    return r;
}

char *strcat(char *d, char *s) {
    char *p = d;
    while (*p) p = p + 1;
    strcpy(p, s);
    return d;
}

char *strdup(char *s) {
    long n = __sl(s) + 1;
    char *p = (char *)malloc(n);
    if (p) strcpy(p, s);
    return p;
}

char *strndup(char *s, unsigned long n) {
    unsigned long i = 0;
    char *p;
    unsigned long j;
    while (i < n && s[i]) i = i + 1;
    p = (char *)malloc((long)(i + 1));
    if (!p) return 0;
    j = 0;
    while (j < i) {
        p[j] = s[j];
        j = j + 1;
    }
    p[i] = 0;
    return p;
}

void *memccpy(void *d, void *s, int c, unsigned long n) {
    char *dd = (char *)d;
    char *ss = (char *)s;
    unsigned long i = 0;
    while (i < n) {
        dd[i] = ss[i];
        if (ss[i] == (char)c) return dd + i + 1;
        i = i + 1;
    }
    return 0;
}

char *strncat(char *d, char *s, unsigned long n) {
    char *p = d;
    unsigned long i = 0;
    while (*p) p = p + 1;
    while (i < n && s[i]) {
        p[i] = s[i];
        i = i + 1;
    }
    p[i] = 0;
    return d;
}

char *strchr(char *s, int c) {
    while (*s) {
        if (*s == (char)c) return s;
        s = s + 1;
    }
    if (c == 0) return s;
    return (char *)0;
}

char *strrchr(char *s, int c) {
    char *last = (char *)0;
    while (*s) {
        if (*s == (char)c) last = s;
        s = s + 1;
    }
    if (c == 0) return s;
    return last;
}

char *strstr(char *h, char *n) {
    long nl = __sl(n);
    if (nl == 0) return h;
    while (*h) {
        if (strncmp(h, n, nl) == 0) return h;
        h = h + 1;
    }
    return (char *)0;
}

void *memchr(void *s, int c, unsigned long n) {
    char *p = (char *)s;
    unsigned long i = 0;
    while (i < n) {
        if (p[i] == (char)c) return p + i;
        i = i + 1;
    }
    return (void *)0;
}

static char *__rcc_strtok_next;

char *strtok(char *s, char *delim) {
    char *start;
    char *p;
    if (s) __rcc_strtok_next = s;
    start = __rcc_strtok_next;
    if (!start) return (char *)0;
    while (*start && strchr(delim, *start)) start = start + 1;
    if (!*start) {
        __rcc_strtok_next = (char *)0;
        return (char *)0;
    }
    p = start;
    while (*p && !strchr(delim, *p)) p = p + 1;
    if (*p) {
        *p = 0;
        __rcc_strtok_next = p + 1;
    } else {
        __rcc_strtok_next = (char *)0;
    }
    return start;
}

char *strerror(int errnum) {
#ifdef __RCC_WIN__
    /* Windows error codes reach errno straight from GetLastError, so the
       access-denied ones answer for themselves. */
    if (errnum == 5 || errnum == 32) return "Permission denied";
#endif
    switch (errnum) {
        case 0: return "No error";
        case 1: return "Operation not permitted";
        case 2: return "No such file or directory";
        case 3: return "No such process";
        case 4: return "Interrupted system call";
        case 5: return "I/O error";
        case 6: return "No such device or address";
        case 7: return "Argument list too long";
        case 8: return "Exec format error";
        case 9: return "Bad file descriptor";
        case 10: return "No child processes";
        case 11: return "Resource temporarily unavailable";
        case 12: return "Not enough memory";
        case 13: return "Permission denied";
        case 14: return "Bad address";
        case 16: return "Device or resource busy";
        case 17: return "File exists";
        case 18: return "Cross-device link";
        case 19: return "No such device";
        case 20: return "Not a directory";
        case 21: return "Is a directory";
        case 22: return "Invalid argument";
        case 23: return "Too many open files in system";
        case 24: return "Too many open files";
        case 25: return "Inappropriate I/O control operation";
        case 27: return "File too large";
        case 28: return "No space left on device";
        case 29: return "Invalid seek";
        case 30: return "Read-only file system";
        case 32: return "Broken pipe";
        case 33: return "Domain error";
        case 34: return "Result too large";
        case 35: return "Resource deadlock avoided";
        case 36: return "File name too long";
        case 37: return "No locks available";
        case 38: return "Function not implemented";
        case 39: return "Directory not empty";
        case 40: return "Too many levels of symbolic links";
        case 75: return "Value too large for defined data type";
        case 84: return "Illegal byte sequence";
        case 95: return "Not supported";
        case 110: return "Connection timed out";
        default: return "Unknown error";
    }
}

char *memset(char *p, int c, long n) {
    long i = 0;
    while (i < n) {
        p[i] = (char)c;
        i = i + 1;
    }
    return p;
}

char *memcpy(char *d, char *s, long n) {
    long i = 0;
    while (i < n) {
        d[i] = s[i];
        i = i + 1;
    }
    return d;
}

char *memmove(char *d, char *s, long n) {
    if (d == s || n <= 0) return d;
    if (d < s) {
        long i = 0;
        while (i < n) {
            d[i] = s[i];
            i = i + 1;
        }
    } else {
        long i = n - 1;
        while (i >= 0) {
            d[i] = s[i];
            i = i - 1;
        }
    }
    return d;
}

int memcmp(char *a, char *b, long n) {
    long i = 0;
    while (i < n) {
        /* Only the sign is defined by the standard, and the Windows C runtime
           returns -1/0/1, so normalise instead of exposing the difference. */
        if (a[i] != b[i]) return a[i] < b[i] ? -1 : 1;
        i = i + 1;
    }
    return 0;
}

int __rcc_popcount(unsigned long x) {
    int n = 0;
    while (x) {
        n = n + 1;
        x = x & (x - 1);
    }
    return n;
}

/* Software fallbacks for the kernel ALTERNATIVE hweight helpers; the inline
 * asm patch blocks are not bound, so the compiler emits these symbols. */
unsigned int __sw_hweight32(unsigned int w) {
    unsigned int n = 0;
    while (w) {
        n = n + 1;
        w = w & (w - 1);
    }
    return n;
}

unsigned long __sw_hweight64(unsigned long w) {
    unsigned long n = 0;
    while (w) {
        n = n + 1;
        w = w & (w - 1);
    }
    return n;
}

static char __heap_area[4194304];
static long __heap_used = 0;
// LIFO free list: a freed block's first 8 user bytes hold the next free pointer.
// The 8-byte size header sits immediately before the user pointer, so realloc
// can recover the old block size without an external header table.
static char *__heap_free = 0;

static long __heap_align(long n) { return (n + 15) & -16; }

char *malloc(long n) {
    char *base;
    long hdr;
    char **prev;
    char *cur;
    if (n < 0) return 0;
    hdr = __heap_align(n);
    // Reuse the first freed block large enough for the request.
    prev = 0;
    cur = __heap_free;
    while (cur) {
        long sz = *(long *)(cur - 8);
        char *next = *(char **)cur;
        if (sz >= hdr) {
            if (prev) { *(char **)prev = next; } else { __heap_free = next; }
            *(long *)(cur - 8) = hdr;
            return cur;
        }
        prev = (char **)cur;
        cur = next;
    }
    if (__heap_used + 8 + hdr > 4194304) return 0;
    base = __heap_area + __heap_used;
    *(long *)base = hdr;
    __heap_used = __heap_used + 8 + hdr;
    return base + 8;
}

void free(char *p) {
    if (!p) return;
    *(char **)p = __heap_free;
    __heap_free = p;
}

void *calloc(unsigned long n, unsigned long sz) {
    unsigned long total;
    char *p;
    // Guard against n*sz wrapping around the address width.
    if (sz != 0 && n > (unsigned long)-1 / sz) return 0;
    total = n * sz;
    p = malloc((long)total);
    if (p) memset(p, 0, (long)total);
    return p;
}

void *realloc(void *p, unsigned long n) {
    char *np;
    long old;
    long c;
    if (!p) return malloc((long)n);
    old = *(long *)((char *)p - 8);
    // Shrink or equal: reuse the current block in place.
    if (old >= (long)n) return p;
    np = malloc((long)n);
    if (!np) return 0;
    c = old;
    if (c > (long)n) c = (long)n;
    memcpy(np, p, c);
    free(p);
    return np;
}

void *aligned_alloc(unsigned long align, unsigned long size) {
    // rcc's heap blocks are 8-byte aligned (the size header precedes the user
    // pointer), so alignment <= 8 is satisfied directly. Larger alignments are
    // rejected with NULL rather than silently returning a misaligned pointer.
    if (align == 0 || (align & (align - 1)) != 0) return 0;
    if (align > 8) return 0;
    if (size == 0 || (size & (align - 1)) != 0) return 0;
    return malloc((long)size);
}

void free_sized(void *p, unsigned long size) {
    (void)size;
    free(p);
}

void free_aligned_sized(void *p, unsigned long align, unsigned long size) {
    (void)align;
    (void)size;
    free(p);
}

long long time(long long *t) {
#ifdef __RCC_X64__
    return __sys_time(t);
#else
    if (t) *t = 0;
    return -1;
#endif
}

int timespec_get(struct timespec *ts, int base) {
#ifdef __RCC_X64__
    if (base == 1 && ts) {
        if (__sys_clock_gettime(0, ts) == 0) return 1;
    }
#else
    (void)ts;
    (void)base;
#endif
    return 0;
}

#ifdef __RCC_WIN64__
unsigned long long __rcc_GetTickCount64(void);
#endif

long clock(void) {
#ifdef __RCC_X64__
    struct timespec ts;
    if (__sys_clock_gettime(2, &ts) != 0) return -1;
    return ts.tv_sec * 1000000L + ts.tv_nsec / 1000L;
#elif defined(__RCC_WIN64__)
    /* Windows measures process time in wall-clock milliseconds; CLOCKS_PER_SEC
       is 1000, so one tick is one clock unit. */
    return (long)__rcc_GetTickCount64();
#else
    return -1;
#endif
}

/* ------------------------------------------------------------------ */
/* Minimal double-precision libm, self-contained C.                    */
/* Correctness first; these are Taylor/argument-reduction series, so   */
/* performance is secondary and documented.                            */
/* ------------------------------------------------------------------ */
static double __rcc_trunc(double x) {
    if (x > -9.0e18 && x < 9.0e18) return (double)(long)x;
    return x;
}

static double __rcc_nan_of(int neg);
static double __rcc_inf_of(int neg);
int __rcc_isnan(double x);
int __rcc_isinf(double x);
int __rcc_signbit(double x);

double floor(double x) {
    double t = __rcc_trunc(x);
    if (x < 0.0 && t != x) return t - 1.0;
    return t;
}

double ceil(double x) {
    double t = __rcc_trunc(x);
    if (x > 0.0 && t != x) return t + 1.0;
    return t;
}

double trunc(double x) {
    return __rcc_trunc(x);
}

double round(double x) {
    if (x >= 0.0) return floor(x + 0.5);
    return ceil(x - 0.5);
}

double fmod(double x, double y) {
    double a;
    double b;
    int neg = 0;
    if (y == 0.0) return __rcc_nan_of(0);
    if (__rcc_isnan(x) || __rcc_isnan(y) || __rcc_isinf(x)) return __rcc_nan_of(0);
    if (__rcc_isinf(y)) return x;
    a = x;
    b = y;
    if (a < 0.0) {
        a = -a;
        neg = 1;
    }
    if (b < 0.0) b = -b;
    while (a >= b) {
        double d = b;
        while (d * 2.0 > d && a >= d * 2.0) d = d * 2.0;
        a = a - d;
    }
    return neg ? -a : a;
}

double exp(double x) {
    double r;
    double term;
    double sum;
    double n;
    int k;
    int i;
    if (x < -745.0) return 0.0;
    if (x > 709.0) return 1.7976931348623157e308;
    k = (int)(x / 0.69314718055994530942);
    r = x - (double)k * 0.69314718055994530942;
    sum = 1.0;
    term = 1.0;
    for (i = 1; i <= 24; i = i + 1) {
        term = term * r / (double)i;
        sum = sum + term;
    }
    n = 1.0;
    if (k >= 0) {
        for (i = 0; i < k; i = i + 1) n = n * 2.0;
    } else {
        for (i = 0; i < -k; i = i + 1) n = n * 0.5;
    }
    return sum * n;
}

double log(double x) {
    int e = 0;
    double m = x;
    double t;
    double s;
    double term;
    int i;
    if (x < 0.0) return __rcc_nan_of(0);
    if (x == 0.0) return __rcc_inf_of(1);
    if (__rcc_isnan(x)) return x;
    if (__rcc_isinf(x)) return x;
    while (m >= 2.0) {
        m = m * 0.5;
        e = e + 1;
    }
    while (m < 1.0) {
        m = m * 2.0;
        e = e - 1;
    }
    t = (m - 1.0) / (m + 1.0);
    s = t;
    term = t;
    for (i = 3; i < 40; i = i + 2) {
        term = term * t * t;
        s = s + term / (double)i;
    }
    return (double)e * 0.69314718055994530942 + 2.0 * s;
}

double pow(double x, double y) {
    int neg = 0;
    double r;
    if (y == 0.0) return 1.0;
    if (__rcc_isnan(x) || __rcc_isnan(y)) return __rcc_nan_of(0);
    if (x == 0.0) {
        if (y < 0.0) return __rcc_inf_of(0);
        return 0.0;
    }
    if (x < 0.0) {
        double yi = __rcc_trunc(y);
        if (yi != y) return __rcc_nan_of(0);
        if (fmod(yi, 2.0) != 0.0) neg = 1;
        x = -x;
    }
    if (x == 1.0) return neg ? -1.0 : 1.0;
    r = exp(y * log(x));
    return neg ? -r : r;
}

double sin(double x) {
    double two_pi = 6.2831853071795864769;
    double neg = 1.0;
    int k;
    double r;
    double term;
    double sum;
    int i;
    if (x < 0.0) {
        neg = -1.0;
        x = -x;
    }
    k = (int)(x / two_pi);
    r = x - (double)k * two_pi;
    sum = r;
    term = r;
    for (i = 1; i <= 10; i = i + 1) {
        term = -term * r * r / (double)((2 * i) * (2 * i + 1));
        sum = sum + term;
    }
    return neg * sum;
}

double cos(double x) {
    double two_pi = 6.2831853071795864769;
    int k;
    double r;
    double term;
    double sum;
    int i;
    if (x < 0.0) x = -x;
    k = (int)(x / two_pi);
    r = x - (double)k * two_pi;
    sum = 1.0;
    term = 1.0;
    for (i = 1; i <= 12; i = i + 1) {
        term = -term * r * r / (double)((2 * i - 1) * (2 * i));
        sum = sum + term;
    }
    return sum;
}

double tan(double x) {
    double c = cos(x);
    if (c == 0.0) return 0.0;
    return sin(x) / c;
}

static double __rcc_pi = 3.14159265358979323846;

double atan(double x) {
    int neg = 0;
    int inv = 0;
    int half = 0;
    double r;
    double sum;
    double term;
    int i;
    if (x < 0.0) {
        neg = 1;
        x = -x;
    }
    if (x > 1.0) {
        inv = 1;
        x = 1.0 / x;
    }
    if (x > 0.5) {
        // atan(x) = pi/4 + atan((x-1)/(x+1)); |(x-1)/(x+1)| <= 1/3 here, so the
        // series converges quickly.
        half = 1;
        r = (x - 1.0) / (x + 1.0);
    } else {
        r = x;
    }
    sum = 0.0;
    term = r;
    for (i = 0; i < 25; i = i + 1) {
        double d = (double)(2 * i + 1);
        double add = term / d;
        if (i % 2 == 0) sum = sum + add;
        else sum = sum - add;
        term = term * r * r;
    }
    if (half) sum = sum + __rcc_pi / 4.0;
    if (inv) sum = __rcc_pi / 2.0 - sum;
    if (neg) sum = -sum;
    return sum;
}

double asin(double x) {
    double d = 1.0 - x * x;
    if (d < 0.0) d = 0.0;
    return atan(x / sqrt(d));
}

double acos(double x) {
    return __rcc_pi / 2.0 - asin(x);
}

double atan2(double y, double x) {
    if (x > 0.0) return atan(y / x);
    if (x < 0.0 && y >= 0.0) return atan(y / x) + __rcc_pi;
    if (x < 0.0 && y < 0.0) return atan(y / x) - __rcc_pi;
    if (y > 0.0) return __rcc_pi / 2.0;
    if (y < 0.0) return -__rcc_pi / 2.0;
    return 0.0;
}

double sinh(double x) {
    double e = exp(x);
    double e2 = exp(-x);
    return (e - e2) / 2.0;
}

double cosh(double x) {
    double e = exp(x);
    double e2 = exp(-x);
    return (e + e2) / 2.0;
}

double tanh(double x) {
    return sinh(x) / cosh(x);
}

struct rcc_dr { unsigned long qh; unsigned long ql; unsigned long rh; unsigned long rl; };

static void __rcc_neg128(unsigned long *hi, unsigned long *lo) {
    unsigned long l = ~(*lo) + 1;
    *hi = ~(*hi) + ((l == 0) ? 1UL : 0UL);
    *lo = l;
}

struct rcc_dr __rcc_udiv128(unsigned long nh, unsigned long nl, unsigned long dh, unsigned long dl) {
    struct rcc_dr r;
    unsigned long rhi = 0, rlo = 0, qhi = 0, qlo = 0;
    int i;
    if (dh == 0 && dl == 0) { __rcc_divzero(); }
    for (i = 127; i >= 0; i--) {
        unsigned long nbit = (nh >> 63) & 1;
        nh = (nh << 1) | (nl >> 63);
        nl = nl << 1;
        unsigned long rc = rlo >> 63;
        rlo = rlo << 1;
        rhi = (rhi << 1) | rc;
        rlo = rlo | nbit;
        if (rhi > dh || (rhi == dh && rlo >= dl)) {
            unsigned long slo = rlo;
            rlo = slo - dl;
            unsigned long bor = (rlo > slo) ? 1UL : 0UL;
            rhi = rhi - dh - bor;
            if (i >= 64) { qhi |= (1UL << (i - 64)); } else { qlo |= (1UL << i); }
        }
    }
    r.qh = qhi;
    r.ql = qlo;
    r.rh = rhi;
    r.rl = rlo;
    return r;
}

struct rcc_dr __rcc_sdiv128(unsigned long nh, unsigned long nl, unsigned long dh, unsigned long dl) {
    int an = (nh >> 63) & 1;
    int bn = (dh >> 63) & 1;
    if (an) { __rcc_neg128(&nh, &nl); }
    if (bn) { __rcc_neg128(&dh, &dl); }
    struct rcc_dr r = __rcc_udiv128(nh, nl, dh, dl);
    if (an ^ bn) { __rcc_neg128(&r.qh, &r.ql); }
    if (an) { __rcc_neg128(&r.rh, &r.rl); }
    return r;
}

int atoi(char *s) {
    int sign = 1;
    int v = 0;
    while (*s == ' ') s = s + 1;    if (*s == '-') {
        sign = -1;
        s = s + 1;
    } else if (*s == '+') {
        s = s + 1;
    }
    while (*s >= 48 && *s <= 57) {
        v = v * 10 + (int)(*s) - 48;
        s = s + 1;
    }
    return v * sign;
}

static char *__rcc_skip_space(char *p) {
    while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\v' || *p == '\f' || *p == '\r') {
        p = p + 1;
    }
    return p;
}

/* Consume the digits of a number in `base`, leaving `*end` on the first
   character that is not one of them. The accumulation happens in 64 bits so
   the 32-bit `long` targets can clamp instead of wrapping; `*over` reports a
   value that does not even fit in 64 bits. */
static unsigned long long __rcc_digits(char *p, int base, char **end, int *over) {
    int d;
    unsigned long long v = 0;
    unsigned long long lim = 18446744073709551615ULL;
    *over = 0;
    while (*p) {
        if (*p >= 48 && *p <= 57) d = (int)(*p) - 48;
        else if (*p >= 97 && *p <= 122) d = (int)(*p) - 97 + 10;
        else if (*p >= 65 && *p <= 90) d = (int)(*p) - 65 + 10;
        else break;
        if (d >= base) break;
        if (v > (lim - (unsigned long long)d) / (unsigned long long)base) {
            *over = 1;
            v = lim;
        } else {
            v = v * (unsigned long long)base + (unsigned long long)d;
        }
        p = p + 1;
    }
    if (end) *end = p;
    return v;
}

#if defined(__RCC_LONG32__) || defined(__RCC_WIN64__) || defined(__RCC_I386__) || defined(__RCC_ILP32__)
#define __RCC_LONG_MAX_64 2147483647ULL
#define __RCC_ULONG_MAX_64 4294967295ULL
#else
#define __RCC_LONG_MAX_64 9223372036854775807ULL
#define __RCC_ULONG_MAX_64 18446744073709551615ULL
#endif

/* Resolve `base == 0` the way the standard says: a 0x prefix means 16, a
   leading 0 means 8, anything else is 10. A base of 16 also accepts 0x, which
   is what glibc, the MSVC runtime and musl all do. Returns the digit start. */
static char *__rcc_int_start(char *p, int *base) {
    if (*base == 0) {
        if (p[0] == '0' && (p[1] == 'x' || p[1] == 'X')) {
            *base = 16;
            return p + 2;
        }
        if (p[0] == '0') {
            *base = 8;
            return p;
        }
        *base = 10;
        return p;
    }
    if (*base == 16 && p[0] == '0' && (p[1] == 'x' || p[1] == 'X')) return p + 2;
    if (*base == 2 && p[0] == '0' && (p[1] == 'b' || p[1] == 'B')) return p + 2;
    return p;
}

long strtol(char *s, char **end, int base) {
    int sign = 1;
    int over = 0;
    char *p;
    char *start;
    char *stop = 0;
    unsigned long long v;
    if (base != 0 && (base < 2 || base > 36)) {
        if (end) *end = s;
        return 0;
    }
    p = __rcc_skip_space(s);
    if (*p == '-') {
        sign = -1;
        p = p + 1;
    } else if (*p == '+') {
        p = p + 1;
    }
    start = __rcc_int_start(p, &base);
    v = __rcc_digits(start, base, &stop, &over);
    if (end) *end = (stop == start) ? s : stop;
    if (sign < 0) {
        if (over || v > __RCC_LONG_MAX_64 + 1ULL) {
            __rcc_errno_store = 34;
            return (long)(-__RCC_LONG_MAX_64 - 1ULL);
        }
        return (long)(0ULL - v);
    }
    if (over || v > __RCC_LONG_MAX_64) {
        __rcc_errno_store = 34;
        return (long)__RCC_LONG_MAX_64;
    }
    return (long)v;
}

long atol(char *s) {
    return strtol(s, 0, 10);
}

unsigned long strtoul(char *s, char **end, int base) {
    int sign = 1;
    int over = 0;
    char *p;
    char *start;
    char *stop = 0;
    unsigned long long v;
    if (base != 0 && (base < 2 || base > 36)) {
        if (end) *end = s;
        return 0;
    }
    p = __rcc_skip_space(s);
    if (*p == '-') {
        sign = -1;
        p = p + 1;
    } else if (*p == '+') {
        p = p + 1;
    }
    start = __rcc_int_start(p, &base);
    v = __rcc_digits(start, base, &stop, &over);
    if (end) *end = (stop == start) ? s : stop;
    if (over || v > __RCC_ULONG_MAX_64) {
        __rcc_errno_store = 34;
        v = __RCC_ULONG_MAX_64;
    }
    if (sign < 0) v = 0ULL - v;
    return (unsigned long)v;
}

long long strtoll(char *s, char **end, int base) {
    int sign = 1;
    int over = 0;
    char *p;
    char *start;
    char *stop = 0;
    unsigned long long v;
    if (base != 0 && (base < 2 || base > 36)) {
        if (end) *end = s;
        return 0;
    }
    p = __rcc_skip_space(s);
    if (*p == '-') {
        sign = -1;
        p = p + 1;
    } else if (*p == '+') {
        p = p + 1;
    }
    start = __rcc_int_start(p, &base);
    v = __rcc_digits(start, base, &stop, &over);
    if (end) *end = (stop == start) ? s : stop;
    if (sign < 0) {
        if (over || v > 9223372036854775808ULL) {
            __rcc_errno_store = 34;
            return -9223372036854775807LL - 1LL;
        }
        return (long long)(0ULL - v);
    }
    if (over || v > 9223372036854775807ULL) {
        __rcc_errno_store = 34;
        return 9223372036854775807LL;
    }
    return (long long)v;
}

unsigned long long strtoull(char *s, char **end, int base) {
    int sign = 1;
    int over = 0;
    char *p;
    char *start;
    char *stop = 0;
    unsigned long long v;
    if (base != 0 && (base < 2 || base > 36)) {
        if (end) *end = s;
        return 0;
    }
    p = __rcc_skip_space(s);
    if (*p == '-') {
        sign = -1;
        p = p + 1;
    } else if (*p == '+') {
        p = p + 1;
    }
    start = __rcc_int_start(p, &base);
    v = __rcc_digits(start, base, &stop, &over);
    if (end) *end = (stop == start) ? s : stop;
    if (over) {
        __rcc_errno_store = 34;
        v = 18446744073709551615ULL;
    }
    if (sign < 0) v = 0ULL - v;
    return v;
}

long long imaxabs(long long v) {
    if (v < 0) return 0 - v;
    return v;
}

long long strtoimax(char *s, char **end, int base) {
    return strtoll(s, end, base);
}

unsigned long long strtoumax(char *s, char **end, int base) {
    return strtoull(s, end, base);
}

double strtod(char *s, char **end) {
    int sign = 1;
    double v = 0.0;
    double frac = 0.0;
    double scale = 0.1;
    int exp = 0;
    int expsign = 1;
    int any = 0;
    char *p = s;
    while (*p == ' ' || *p == '\t' || *p == '\n') p = p + 1;
    if (*p == '-') {
        sign = -1;
        p = p + 1;
    } else if (*p == '+') {
        p = p + 1;
    }
    while (*p >= '0' && *p <= '9') {
        v = v * 10.0 + (double)(*p - '0');
        any = 1;
        p = p + 1;
    }
    if (*p == '.') {
        p = p + 1;
        while (*p >= '0' && *p <= '9') {
            frac = frac + (double)(*p - '0') * scale;
            scale = scale * 0.1;
            any = 1;
            p = p + 1;
        }
    }
    if (any && (*p == 'e' || *p == 'E')) {
        p = p + 1;
        if (*p == '-') {
            expsign = -1;
            p = p + 1;
        } else if (*p == '+') {
            p = p + 1;
        }
        while (*p >= '0' && *p <= '9') {
            exp = exp * 10 + (*p - '0');
            p = p + 1;
        }
    }
    if (end) *end = p;
    v = v + frac;
    exp = exp * expsign;
    while (exp > 0) {
        v = v * 10.0;
        exp = exp - 1;
    }
    while (exp < 0) {
        v = v * 0.1;
        exp = exp + 1;
    }
    v = v * (double)sign;
    /* A value that overflows a double comes back as +-inf with ERANGE set,
       which is what glibc, musl and the MSVC runtime all do. */
    if (!(v <= 1.7976931348623157e308) || !(v >= -1.7976931348623157e308)) {
        __rcc_errno_store = 34;
    }
    return v;
}

double atof(char *s) {
    return strtod(s, 0);
}

static void __qsort_swap(char *a, char *b, unsigned long size) {
    unsigned long i = 0;
    while (i < size) {
        char t = a[i];
        a[i] = b[i];
        b[i] = t;
        i = i + 1;
    }
}

void qsort(void *base, unsigned long nmemb, unsigned long size, int (*cmp)(void *, void *)) {
    char *arr = (char *)base;
    unsigned long i;
    unsigned long j;
    if (nmemb < 2) return;
    for (i = 1; i < nmemb; i = i + 1) {
        j = i;
        while (j > 0 && cmp(arr + (j - 1) * size, arr + j * size) > 0) {
            __qsort_swap(arr + (j - 1) * size, arr + j * size, size);
            j = j - 1;
        }
    }
}

void *bsearch(void *key, void *base, unsigned long nmemb, unsigned long size, int (*cmp)(void *, void *)) {
    char *arr = (char *)base;
    unsigned long lo = 0;
    unsigned long hi = nmemb;
    while (lo < hi) {
        unsigned long mid = lo + (hi - lo) / 2;
        int c = cmp(key, arr + mid * size);
        if (c < 0) {
            hi = mid;
        } else if (c > 0) {
            lo = mid + 1;
        } else {
            return arr + mid * size;
        }
    }
    return (void *)0;
}

int abs(int v) {
    if (v < 0) return -v;
    return v;
}

long labs(long v) {
    if (v < 0) return -v;
    return v;
}

static unsigned long __rcc_rand_seed = 1;

void srand(unsigned int seed) {
    __rcc_rand_seed = seed;
}

int rand(void) {
    __rcc_rand_seed = __rcc_rand_seed * 1103515245 + 12345;
    return (int)((__rcc_rand_seed >> 16) & 0x7fff);
}

static void (*__rcc_atexit_fns[32])(void);
static int __rcc_atexit_count;

int atexit(void (*fn)(void)) {
    if (__rcc_atexit_count < 32) {
        __rcc_atexit_fns[__rcc_atexit_count] = fn;
        __rcc_atexit_count = __rcc_atexit_count + 1;
        return 0;
    }
    return -1;
}

void exit(int code) {
    int i = __rcc_atexit_count - 1;
    while (i >= 0) {
        __rcc_atexit_fns[i]();
        i = i - 1;
    }
    _exit(code);
}

#ifdef __RCC_WIN__
// A PE image is not handed an argv/envp pair the way an ELF _start is, so the
// environment has to be asked for. GetEnvironmentStringsA returns one block of
// NUL terminated NAME=VALUE strings ending with an empty string; getenv wants
// an array of pointers, so the block is indexed once and cached.
static char *__rcc_env_block;
static char *__rcc_env_vec[512];
char *__rcc_GetEnvironmentStringsA(void);

static void __rcc_win_environ(void)
{
    char *p;
    int n = 0;
    if (__rcc_environ) return;
    if (!__rcc_env_block) __rcc_env_block = __rcc_GetEnvironmentStringsA();
    if (!__rcc_env_block) return;
    p = __rcc_env_block;
    while (*p && n < 511) {
        __rcc_env_vec[n] = p;
        n++;
        while (*p) p++;
        p++;
    }
    __rcc_env_vec[n] = (char *)0;
    __rcc_environ = __rcc_env_vec;
}

// Windows environment variable names are case-insensitive, and the block keeps
// whatever case the variable was created with ("Path", not "PATH"), so getenv
// has to compare without regard to case - exactly what the system CRT does.
static int __rcc_ncaseeq(char *a, char *b, long n) {
    long i = 0;
    while (i < n) {
        int ca = a[i];
        int cb = b[i];
        if (ca >= 65 && ca <= 90) ca = ca + 32;
        if (cb >= 65 && cb <= 90) cb = cb + 32;
        if (ca != cb) return 0;
        if (ca == 0) return 0;
        i = i + 1;
    }
    return 1;
}
#endif

char *getenv(char *name) {
    char **e;
    long nl;
#ifdef __RCC_WIN__
    __rcc_win_environ();
#endif
    if (!__rcc_environ) return (char *)0;
    nl = __sl(name);
    e = __rcc_environ;
    while (*e) {
#ifdef __RCC_WIN__
        if (__rcc_ncaseeq(*e, name, nl) && (*e)[nl] == '=') {
            return *e + nl + 1;
        }
#else
        if (strncmp(*e, name, nl) == 0 && (*e)[nl] == '=') {
            return *e + nl + 1;
        }
#endif
        e = e + 1;
    }
    return (char *)0;
}

int system(char *cmd) {
    // fork/exec/wait is not implemented; return an explicit failure.
    (void)cmd;
    return -1;
}

void abort(void) {
    _exit(131);
}

#ifdef __RCC_WIN__
long __rcc_CreateFileA(char *name, long access, long share, long sa, long disp, long attr, long tmpl);
int __rcc_CloseHandle(long h);
int __rcc_WriteFile(long h, char *buf, long n, int *written, long ov);
int __rcc_ReadFile(long h, char *buf, long n, int *got, long ov);
long __rcc_GetStdHandle(long which);
long __rcc_DeleteFileA(char *name);
long __rcc_MoveFileA(char *old, char *newp);
long __rcc_SetFilePointer(long h, long dist, long *high, long method);
long __rcc_GetLastError(void);
unsigned long long __rcc_GetTickCount64(void);
#else
long __sys_open(char *path, int flags);
long __sys_close(long fd);
long __sys_write_fd(long fd, char *buf, long n);
long __sys_read(long fd, char *buf, long n);
long __sys_unlink(char *path);
long __sys_rename(char *old, char *newp);
#endif

struct _RCC_FILE {
    long fd;
    int eof;
    int err;
};

static struct _RCC_FILE __rcc_files[16];
static int __rcc_file_used[16];

static struct _RCC_FILE __rcc_file_stdin = {0, 0};
static struct _RCC_FILE __rcc_file_stdout = {1, 0};
static struct _RCC_FILE __rcc_file_stderr = {2, 0};
FILE *stdin;
FILE *stdout;
FILE *stderr;

/* rcc's ELF backend does not patch pointer initialisers that live inside the
 * built-in runtime object, so the three standard streams are wired up at run
 * time instead of with static initialisers. Every stdio entry point calls this
 * before it touches a FILE pointer, and _start calls it once before main. */
static int __rcc_stdio_ready;
void __rcc_stdio_setup(void) {
    if (__rcc_stdio_ready != 0) return;
    __rcc_stdio_ready = 1;
    stdin = &__rcc_file_stdin;
    stdout = &__rcc_file_stdout;
    stderr = &__rcc_file_stderr;
}

/* Windows headers spell the standard streams as __acrt_iob_func(n); returning
 * rcc's own FILE objects keeps the whole stdio path on one FILE layout. */
void *__acrt_iob_func(int idx) {
    if (idx == 0) return (void *)stdin;
    if (idx == 1) return (void *)stdout;
    if (idx == 2) return (void *)stderr;
    return (void *)0;
}

/* open a file: m = 0 read-only / 1 write (truncate) / 2 append */
static long __rcc_open(char *path, int m) {
#ifdef __RCC_WIN__
    /* GENERIC_READ is always granted: a stream opened with '+' must read too,
       and Windows is happy to hand out read+write access for the same call. */
    long access = 0x80000000;
    long disp = 3;
    long h;
    if (m == 3) access = 0xC0000000;
    if (m == 1 || m == 4) {
        access = 0xC0000000;
        disp = 2;
    }
    if (m == 2 || m == 5) {
        access = 0xC0000000;
        disp = 4;
    }
    h = __rcc_CreateFileA(path, access, 3, 0, disp, 128, 0);
    if (h == -1) {
        __rcc_errno_store = (int)__rcc_GetLastError();
        return -1;
    }
    /* OPEN_ALWAYS leaves the pointer at the start; append modes belong at the
       end of the existing data. */
    if (m == 2 || m == 5) {
        long hi = 0;
        __rcc_SetFilePointer(h, 0, &hi, 2);
    }
    return h;
#else
    long r;
    if (m == 0) r = __sys_open(path, 0);
    else if (m == 1) r = __sys_open(path, 577);
    else if (m == 2) r = __sys_open(path, 1089);
    else if (m == 3) r = __sys_open(path, 2);
    else if (m == 4) r = __sys_open(path, 578);
    else r = __sys_open(path, 1090);
    if (r < 0) {
        __rcc_errno_store = (int)(-r);
        return -1;
    }
    return r;
#endif
}

static long __rcc_write_fd(long fd, char *buf, long n) {
#ifdef __RCC_WIN__
    int done;
    long h = fd;
    done = 0;
    if (h == 1) h = __rcc_GetStdHandle(-11);
    if (h == 2) h = __rcc_GetStdHandle(-12);
    if (!__rcc_WriteFile(h, buf, n, &done, 0)) return -1;
    return (long)done;
#else
    return __sys_write_fd(fd, buf, n);
#endif
}

int __rcc_vfprintf2(long fd, char *fmt) {
    char buf[8192];
    int n;
    if (fd < 0) return -1;
    n = __rcc_format2(buf, 8192, fmt);
    if (n > 8191) n = 8191;
    __rcc_write_fd(fd, buf, n);
    return n;
}

// Divide-by-zero trap: write an English diagnostic to fd 2 then exit 131.
// noreturn by contract; the scalar Div/Mod check in codegen.rs and the 128-bit
// helpers both route here.
void __rcc_divzero(void) {
    __rcc_write_fd(2, "rcc: division by zero\n", 22);
    _exit(131);
}

static long __rcc_read_fd(long fd, char *buf, long n) {
#ifdef __RCC_WIN__
    int got;
    long h = fd;
    got = 0;
    if (h == 0) h = __rcc_GetStdHandle(-10);
    if (!__rcc_ReadFile(h, buf, n, &got, 0)) return -1;
    return (long)got;
#else
    return __sys_read(fd, buf, n);
#endif
}

static long __rcc_close(long fd) {
#ifdef __RCC_WIN__
    return __rcc_CloseHandle(fd) ? 0 : -1;
#else
    return __sys_close(fd);
#endif
}

FILE *fopen(char *path, char *mode) {
    int m = 0;
    int i = 0;
    int plus = 0;
    long fd;
    struct _RCC_FILE *f;
    char c = *mode;
    char *q = mode;
    /* A '+' anywhere in the mode string makes the stream read-write; the
       position of the letter chooses create/truncate/append. */
    while (*q) {
        if (*q == '+') plus = 1;
        q = q + 1;
    }
    if (c == 'w') m = plus ? 4 : 1;
    else if (c == 'a') m = plus ? 5 : 2;
    else if (plus) m = 3;
    while (i < 16 && __rcc_file_used[i] != 0) i = i + 1;
    if (i >= 16) return (FILE *)0;
    fd = __rcc_open(path, m);
    if (fd < 0) return (FILE *)0;
    __rcc_file_used[i] = 1;
    f = &__rcc_files[i];
    f->fd = fd;
    f->eof = 0;
    f->err = 0;
    return (FILE *)f;
}

static int __rcc_file_index(FILE *fp) {
    int i = 0;
    while (i < 16) {
        if (fp == (FILE *)&__rcc_files[i]) return i;
        i = i + 1;
    }
    return -1;
}

int fclose(FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    int i;
    if (!f) return -1;
    i = __rcc_file_index(fp);
    __rcc_close(f->fd);
    f->fd = -1;
    if (i >= 0) __rcc_file_used[i] = 0;
    return 0;
}

unsigned long fwrite(void *p, unsigned long sz, unsigned long n, FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    unsigned long total = sz * n;
    long done = 0;
    if (!f || f->fd < 0) return 0;
    while (done < total) {
        long w = __rcc_write_fd(f->fd, (char *)p + done, total - done);
        if (w <= 0) break;
        done += w;
    }
    return (unsigned long)(done / sz);
}

unsigned long fread(void *p, unsigned long sz, unsigned long n, FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    unsigned long total = sz * n;
    long done = 0;
    if (!f || f->fd < 0) return 0;
    while (done < total) {
        long r = __rcc_read_fd(f->fd, (char *)p + done, total - done);
        if (r <= 0) {
            f->eof = 1;
            break;
        }
        done += r;
    }
    return (unsigned long)(done / sz);
}

int fflush(FILE *fp) {
    if (fp == fp) return 0;
    return 0;
}

int feof(FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    if (!f) return 1;
    return f->eof;
}

int fgetc(FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    char b[1];
    long r;
    if (!f) return -1;
    r = __rcc_read_fd(f->fd, b, 1);
    if (r <= 0) {
        f->eof = 1;
        return -1;
    }
    return (int)(unsigned char)b[0];
}

int getchar(void) {
    return fgetc(stdin);
}

int fputc(int c, FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    char b[1];
    b[0] = (char)c;
    if (!f) return -1;
    __rcc_write_fd(f->fd, b, 1);
    return c;
}

char *fgets(char *s, int n, FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    long i = 0;
    long r;
    char b[1];
    if (!f || n <= 0) return (char *)0;
    while (i < (long)n - 1) {
        r = __rcc_read_fd(f->fd, b, 1);
        if (r <= 0) {
            f->eof = 1;
            break;
        }
        s[i] = b[0];
        i = i + 1;
        if (b[0] == '\n') break;
    }
    s[i] = 0;
    return i == 0 ? (char *)0 : s;
}

int fputs(char *s, FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    long n = __sl(s);
    if (!f) return -1;
    __rcc_write_fd(f->fd, s, n);
    return 0;
}

int fseek(FILE *fp, long off, int whence) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    long h;
    long hi;
    long r;
    if (!f || f->fd < 0) return -1;
    f->eof = 0;
#if defined(__RCC_WIN__)
    h = f->fd;
    if (h == 1) h = __rcc_GetStdHandle(-11);
    if (h == 2) h = __rcc_GetStdHandle(-12);
#ifdef __RCC_WIN64__
    hi = (long)((long long)off >> 32);
#else
    /* On the 32-bit targets `long` is 32 bits wide and long long collapses to
       the same width, so a shift by 32 would be undefined; the high word of a
       file offset is always zero there. */
    hi = 0;
#endif
    r = __rcc_SetFilePointer(h, off, &hi, whence);
    return r == -1 ? -1 : 0;
#else
    return __sys_lseek(f->fd, off, whence) < 0 ? -1 : 0;
#endif
}

long ftell(FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    long h;
    long hi;
    long lo;
    if (!f || f->fd < 0) return -1;
#if defined(__RCC_WIN__)
    h = f->fd;
    if (h == 1) h = __rcc_GetStdHandle(-11);
    if (h == 2) h = __rcc_GetStdHandle(-12);
    hi = 0;
    lo = __rcc_SetFilePointer(h, 0, &hi, 1);
    return lo;
#else
    return __sys_lseek(f->fd, 0, 1);
#endif
}

void rewind(FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    if (!f) return;
    fseek(fp, 0, 0);
    f->eof = 0;
}

int ungetc(int c, FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    if (!f || f->fd < 0) return -1;
    if (fseek(fp, -1, 1) != 0) return -1;
    f->eof = 0;
    return c;
}

int setvbuf(FILE *fp, char *buf, int mode, unsigned long size) {
    // rcc streams are unbuffered; any buffering request is accepted as no-op.
    (void)fp;
    (void)buf;
    (void)mode;
    (void)size;
    return 0;
}

int setbuf(FILE *fp, char *buf) {
    (void)fp;
    (void)buf;
    return 0;
}

int putc(int c, FILE *fp) {
    return fputc(c, fp);
}

int getc(FILE *fp) {
    return fgetc(fp);
}

int ferror(FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    if (!f) return 1;
    return f->err;
}

void clearerr(FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    if (!f) return;
    f->eof = 0;
    f->err = 0;
}

long long fgetpos(FILE *fp, long long *pos) {
    long here = ftell(fp);
    if (here < 0) return -1;
    if (pos) *pos = (long long)here;
    return 0;
}

int fsetpos(FILE *fp, long long *pos) {
    if (!pos) return -1;
    return fseek(fp, (long)*pos, 0);
}

static int __rcc_tmp_seq;

char *tmpnam(char *s) {
    static char name[32];
    char *p = s ? s : name;
    int n = __rcc_tmp_seq + 1;
    int i;
    __rcc_tmp_seq = n;
    p[0] = 'r';
    p[1] = 'c';
    p[2] = 'c';
    p[3] = 't';
    p[4] = 'm';
    p[5] = 'p';
    i = 0;
    if (n >= 10000) {
        p[6] = (char)('0' + n / 10000);
        i = 1;
        n = n % 10000;
    }
    p[6 + i] = (char)('0' + n / 1000);
    p[7 + i] = (char)('0' + n / 100 % 10);
    p[8 + i] = (char)('0' + n / 10 % 10);
    p[9 + i] = (char)('0' + n % 10);
    p[10 + i] = '.';
    p[11 + i] = 't';
    p[12 + i] = 'm';
    p[13 + i] = 'p';
    p[14 + i] = 0;
    return p;
}

FILE *tmpfile(void) {
    char *n = tmpnam((char *)0);
    return fopen(n, "w+");
}

FILE *freopen(char *path, char *mode, FILE *fp) {
    struct _RCC_FILE *f = (struct _RCC_FILE *)fp;
    int m = 0;
    char c;
    long fd;
    if (!f || !path || !mode) return (FILE *)0;
    c = *mode;
    if (c == 'w') m = 1;
    if (c == 'a') m = 2;
    if (f->fd > 2) __rcc_close(f->fd);
    f->fd = -1;
    fd = __rcc_open(path, m);
    if (fd < 0) return (FILE *)0;
    f->fd = fd;
    f->eof = 0;
    f->err = 0;
    if (fp == (FILE *)&__rcc_file_stdout) __rcc_stdout_fd = fd;
    return fp;
}

#if !defined(__RCC_X64__) && !defined(__RCC_WIN64__)
// The variadic formatting shim only exists on x86-64; other backends return
// an explicit failure instead of silently producing wrong output. fprintf is
// not in this list: every backend's crt()/crt_win32() grows a shim for it and
// hands the walk to __rcc_vfprintf2, exactly like printf.
int vprintf(char *fmt, void *ap) {
    (void)fmt;
    (void)ap;
    return -1;
}

int vfprintf(FILE *fp, char *fmt, void *ap) {
    (void)fp;
    (void)fmt;
    (void)ap;
    return -1;
}

int vsprintf(char *buf, char *fmt, void *ap) {
    (void)buf;
    (void)fmt;
    (void)ap;
    return -1;
}

int vsnprintf(char *buf, unsigned long n, char *fmt, void *ap) {
    (void)buf;
    (void)n;
    (void)fmt;
    (void)ap;
    return -1;
}

int vscanf(char *fmt, void *ap) {
    (void)fmt;
    (void)ap;
    return -1;
}

int vfscanf(FILE *fp, char *fmt, void *ap) {
    (void)fp;
    (void)fmt;
    (void)ap;
    return -1;
}

int vsscanf(char *str, char *fmt, void *ap) {
    (void)str;
    (void)fmt;
    (void)ap;
    return -1;
}
#endif

#ifdef __RCC_X64__
/* A va_list on System V is {unsigned gp_offset; unsigned fp_offset; void
 * *overflow_arg_area; void *reg_save_area;}. The formatter walks the state the
 * fixed-arity shims (printf, fprintf, scanf ...) build out of their own
 * arguments, so a v* entry point only has to point that state at the caller's
 * save area and it gets the same walk for free. */
static void __rcc_va_prime(void *ap) {
    unsigned long *w = (unsigned long *)ap;
    unsigned long gp = w[0] & 0xffffffffUL;
    unsigned long fp = (w[0] >> 32) & 0xffffffffUL;
    char *overflow = (char *)w[1];
    char *save = (char *)w[2];
    int n = 0;
    __rcc_regs = (long *)(save + gp);
    __rcc_nreg = (int)((48 - gp) / 8);
    __rcc_rbase = 0;
    __rcc_stk = (long *)overflow;
    __rcc_fi0 = 0;
    while (n < 8 && fp + (unsigned long)(n * 16) < 176) {
        __rcc_fregs[n] = *(double *)(save + fp + n * 16);
        n = n + 1;
    }
    __rcc_nfreg = n;
}

int vprintf(char *fmt, void *ap) {
    __rcc_va_prime(ap);
    return __rcc_vprintf2(fmt);
}

int vfprintf(FILE *fp, char *fmt, void *ap) {
    __rcc_va_prime(ap);
    return __rcc_vfprintf2(fp->fd, fmt);
}

int vsprintf(char *buf, char *fmt, void *ap) {
    __rcc_va_prime(ap);
    return __rcc_format2(buf, 2000000000, fmt);
}

int vsnprintf(char *buf, unsigned long n, char *fmt, void *ap) {
    __rcc_va_prime(ap);
    return __rcc_format2(buf, (int)n, fmt);
}

int vscanf(char *fmt, void *ap) {
    __rcc_va_prime(ap);
    __rcc_scan_mode = 0;
    __rcc_scan_src = 0;
    return __rcc_vscan(fmt);
}

int vfscanf(FILE *fp, char *fmt, void *ap) {
    __rcc_va_prime(ap);
    __rcc_scan_mode = 2;
    __rcc_scan_src = (char *)fp;
    return __rcc_vscan(fmt);
}

int vsscanf(char *str, char *fmt, void *ap) {
    __rcc_va_prime(ap);
    __rcc_scan_mode = 1;
    __rcc_scan_src = str;
    return __rcc_vscan(fmt);
}
#endif

int remove(char *path) {
#ifdef __RCC_WIN__
    return __rcc_DeleteFileA(path) ? 0 : -1;
#else
    long r = __sys_unlink(path);
    return r < 0 ? -1 : 0;
#endif
}

/* POSIX spelling of remove(3). MSVC exports the same work as _unlink, so both
   names are defined here and <io.h> / <unistd.h> declare them. */
int unlink(char *path) {
#ifdef __RCC_WIN__
    return __rcc_DeleteFileA(path) ? 0 : -1;
#else
    long r = __sys_unlink(path);
    return r < 0 ? -1 : 0;
#endif
}

int _unlink(char *path) {
    return unlink(path);
}

int rename(char *old, char *newp) {
#ifdef __RCC_WIN__
    return __rcc_MoveFileA(old, newp) ? 0 : -1;
#else
    long r = __sys_rename(old, newp);
    return r < 0 ? -1 : 0;
#endif
}

struct __rcc_scin {
    int mode;
    char *mem;
    long mempos;
    void *f;
    char back;
    int have_back;
};

static int __sc_ws(int c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f';
}

static int __sc_getc(struct __rcc_scin *in) {
    char b[1];
    long fd;
    long r;
    if (in->have_back) {
        in->have_back = 0;
        return (int)(unsigned char)in->back;
    }
    if (in->mode == 1) {
        char c = in->mem[in->mempos];
        if (c == 0) return -1;
        in->mempos = in->mempos + 1;
        return (int)(unsigned char)c;
    }
    if (in->mode == 2) {
        fd = ((struct _RCC_FILE *)in->f)->fd;
    } else {
        fd = 0;
    }
    r = __rcc_read_fd(fd, b, 1);
    if (r <= 0) {
        if (in->mode == 2) ((struct _RCC_FILE *)in->f)->eof = 1;
        return -1;
    }
    return (int)(unsigned char)b[0];
}

static void __sc_ungetc(struct __rcc_scin *in, int c) {
    if (c >= 0) {
        in->back = (char)c;
        in->have_back = 1;
    }
}

static long __sc_arg(int i) {
#ifdef __RCC_WIN64__
    return __rcc_argp(i);
#else
    return __rcc_arg(i);
#endif
}

static void __sc_unsupported(char conv) {
    char msg[48];
    long n = 0;
    static const char pre[] = "rcc: unsupported scanf conversion '%";
    static const char post[] = "'\n";
    long k = 0;
    while (pre[k]) { msg[n] = pre[k]; n = n + 1; k = k + 1; }
    msg[n] = conv; n = n + 1;
    k = 0;
    while (post[k]) { msg[n] = post[k]; n = n + 1; k = k + 1; }
    __rcc_write_fd(2, msg, n);
}

static int __sc_double_dig;
static double __sc_double(struct __rcc_scin *in) {
    int g;
    int sign = 1;
    double v = 0.0;
    double frac = 0.0;
    double scale = 0.1;
    int exp = 0;
    int expsign = 1;
    int dig = 0;
    g = __sc_getc(in);
    while (g != -1 && __sc_ws(g)) g = __sc_getc(in);
    if (g == '-') {
        sign = -1;
        g = __sc_getc(in);
    } else if (g == '+') {
        g = __sc_getc(in);
    }
    while (g >= '0' && g <= '9') {
        v = v * 10.0 + (double)(g - '0');
        dig = 1;
        g = __sc_getc(in);
    }
    if (g == '.') {
        g = __sc_getc(in);
        while (g >= '0' && g <= '9') {
            frac = frac + (double)(g - '0') * scale;
            scale = scale * 0.1;
            dig = 1;
            g = __sc_getc(in);
        }
    }
    if (g == 'e' || g == 'E') {
        g = __sc_getc(in);
        if (g == '-') {
            expsign = -1;
            g = __sc_getc(in);
        } else if (g == '+') {
            g = __sc_getc(in);
        }
        while (g >= '0' && g <= '9') {
            exp = exp * 10 + (g - '0');
            dig = 1;
            g = __sc_getc(in);
        }
    }
    if (g != -1) __sc_ungetc(in, g);
    v = v + frac;
    exp = exp * expsign;
    while (exp > 0) {
        v = v * 10.0;
        exp = exp - 1;
    }
    while (exp < 0) {
        v = v * 0.1;
        exp = exp + 1;
    }
    __sc_double_dig = dig;
    return v * (double)sign;
}

// Minimal scanf core: supports %d, %s, %c. Reads varargs through the
// register/stack arrays filled by the per-backend scanf shims.
int __rcc_vscan(char *fmt) {
    struct __rcc_scin in;
    int ai = 0;
    int matched = 0;
    int g;
    in.mode = __rcc_scan_mode;
    in.mem = __rcc_scan_src;
    in.mempos = 0;
    in.f = __rcc_scan_src;
    in.have_back = 0;
#ifdef __RCC_I386__
    // i386 walks the stack arg area through a byte cursor; prime it from the
    // saved stack slot (mirrors __rcc_format2). Without this it starts at NULL.
    __rcci_p = (char *)__rcc_stk;
#endif

    while (*fmt) {
        char c = *fmt;
        if (c != 37) {
            if (__sc_ws(c)) {
                g = __sc_getc(&in);
                while (g != -1 && __sc_ws(g)) g = __sc_getc(&in);
                if (g != -1) __sc_ungetc(&in, g);
            } else {
                g = __sc_getc(&in);
                if (g != c) {
                    if (g != -1) __sc_ungetc(&in, g);
                    break;
                }
            }
            fmt = fmt + 1;
            continue;
        }
        fmt = fmt + 1;
        // skip an optional field width (digits), assignment suppression and
        // any length modifier; the conversion specifier is the next plain letter.
        while (*fmt == '*' || (*fmt >= '0' && *fmt <= '9')) { fmt = fmt + 1; }
        while (*fmt == 'l' || *fmt == 'h' || *fmt == 'L' || *fmt == 'z' || *fmt == 'Z') {
            fmt = fmt + 1;
        }
        {
            char conv = *fmt;
            long p;
            if (conv == 'd' || conv == 'i' || conv == 'u' || conv == 'x' || conv == 'X' || conv == 'o') {
                int sign = 1;
                unsigned long v = 0;
                int dig = 0;
                int base = 10;
                if (conv == 'x' || conv == 'X') base = 16;
                else if (conv == 'o') base = 8;
                else if (conv == 'i') base = 0;
                g = __sc_getc(&in);
                while (g != -1 && __sc_ws(g)) g = __sc_getc(&in);
                if (g == '-') { sign = -1; g = __sc_getc(&in); }
                else if (g == '+') { g = __sc_getc(&in); }
                if (base == 0) {
                    base = 10;
                    if (g == '0') {
                        int n2 = __sc_getc(&in);
                        if (n2 == 'x' || n2 == 'X') {
                            base = 16;
                            g = __sc_getc(&in);
                        } else {
                            base = 8;
                            g = '0';
                            if (n2 != -1) __sc_ungetc(&in, n2);
                        }
                    }
                } else if (base == 16 && g == '0') {
                    int n2 = __sc_getc(&in);
                    if (n2 == 'x' || n2 == 'X') {
                        g = __sc_getc(&in);
                    } else if (n2 != -1) {
                        __sc_ungetc(&in, n2);
                    }
                }
                while (g != -1) {
                    int d = -1;
                    if (g >= '0' && g <= '9') d = g - '0';
                    else if (g >= 'a' && g <= 'f') d = g - 'a' + 10;
                    else if (g >= 'A' && g <= 'F') d = g - 'A' + 10;
                    if (d < 0 || d >= base) break;
                    v = v * (unsigned long)base + (unsigned long)d;
                    g = __sc_getc(&in);
                    dig = 1;
                }
                if (g != -1) __sc_ungetc(&in, g);
                if (!dig) break;
                p = __sc_arg(ai);
                ai = ai + 1;
                if (conv == 'u' || conv == 'x' || conv == 'X' || conv == 'o') {
                    unsigned int uv = (unsigned int)v;
                    if (sign < 0) uv = 0 - uv;
                    *(unsigned int *)p = uv;
                } else {
                    *(int *)p = (int)((long)v * sign);
                }
                matched = matched + 1;
            } else if (conv == 'f' || conv == 'F' || conv == 'e' || conv == 'E' || conv == 'g' || conv == 'G') {
                double v = __sc_double(&in);
                if (!__sc_double_dig) break;
                p = __sc_arg(ai);
                ai = ai + 1;
                *(double *)p = v;
                matched = matched + 1;
            } else if (conv == 's') {
                char *out;
                long k = 0;
                g = __sc_getc(&in);
                while (g != -1 && __sc_ws(g)) g = __sc_getc(&in);
                p = __sc_arg(ai);
                ai = ai + 1;
                out = (char *)p;
                while (g != -1 && !__sc_ws(g)) {
                    out[k] = (char)g;
                    k = k + 1;
                    g = __sc_getc(&in);
                }
                if (g != -1) __sc_ungetc(&in, g);
                out[k] = 0;
                matched = matched + 1;
            } else if (conv == 'c') {
                p = __sc_arg(ai);
                ai = ai + 1;
                g = __sc_getc(&in);
                if (g == -1) break;
                *(char *)p = (char)g;
                matched = matched + 1;
            } else {
                __sc_unsupported(conv);
                break;
            }
        }
        fmt = fmt + 1;
    }
    return matched;
}

void perror(char *s) {
    char *m;
    long n;
    m = strerror(__rcc_errno_store);
    if (s && *s) {
        n = 0;
        while (s[n]) n = n + 1;
        __rcc_write_fd(2, s, n);
        __rcc_write_fd(2, ": ", 2);
    }
    __rcc_write_fd(2, m, __sl(m));
    __rcc_write_fd(2, "\n", 1);
}

struct lconv {
    char *decimal_point;
    char *thousands_sep;
    char *grouping;
    char *int_curr_symbol;
    char *currency_symbol;
    char *mon_decimal_point;
    char *mon_thousands_sep;
    char *mon_grouping;
    char *positive_sign;
    char *negative_sign;
    char int_frac_digits;
    char frac_digits;
    char p_cs_precedes;
    char p_sep_by_space;
    char n_cs_precedes;
    char n_sep_by_space;
    char p_sign_posn;
    char n_sign_posn;
    char int_p_cs_precedes;
    char int_p_sep_by_space;
    char int_n_cs_precedes;
    char int_n_sep_by_space;
    char int_p_sign_posn;
    char int_n_sign_posn;
};

static char __rcc_loc_dot[2] = {'.', 0};
static char __rcc_loc_empty[1] = {0};
static char __rcc_loc_c[2] = {'C', 0};
static struct lconv __rcc_lconv = {
    __rcc_loc_dot, __rcc_loc_empty, __rcc_loc_empty,
    __rcc_loc_empty, __rcc_loc_empty, __rcc_loc_dot,
    __rcc_loc_empty, __rcc_loc_empty, __rcc_loc_empty,
    __rcc_loc_empty,
    127, 127, 127, 127, 127, 127, 127, 127,
    127, 127, 127, 127, 127, 127
};

char *setlocale(int category, char *locale) {
    if (locale == 0) return __rcc_loc_c;
    if (locale[0] == 0) return __rcc_loc_c;
    if (locale[0] == 'C' && locale[1] == 0) return __rcc_loc_c;
    if (locale[0] == 'P' && locale[1] == 'O' && locale[2] == 'S'
        && locale[3] == 'I' && locale[4] == 'X' && locale[5] == 0) {
        return __rcc_loc_c;
    }
    return 0;
}

struct lconv *localeconv(void) {
    return &__rcc_lconv;
}

/* ------------------------------------------------------------------ */
/* IEEE 754 inspection helpers                                        */
/* ------------------------------------------------------------------ */

union __rcc_fp {
    double d;
    unsigned long long u;
};

static double __rcc_nan_of(int neg) {
    union __rcc_fp v;
    v.u = 0x7ff8000000000000ULL;
    if (neg) v.u = 0xfff8000000000000ULL;
    return v.d;
}

static double __rcc_inf_of(int neg) {
    union __rcc_fp v;
    v.u = 0x7ff0000000000000ULL;
    if (neg) v.u = 0xfff0000000000000ULL;
    return v.d;
}

double __rcc_nan_value(void) {
    return __rcc_nan_of(0);
}

double __rcc_inf_value(void) {
    return __rcc_inf_of(0);
}

double nan(char *tag) {
    tag = tag;
    return __rcc_nan_of(0);
}

int __rcc_isnan(double x) {
    union __rcc_fp v;
    v.d = x;
    return ((v.u >> 52) & 0x7ff) == 0x7ff && (v.u & 0xfffffffffffffULL) != 0;
}

int __rcc_isinf(double x) {
    union __rcc_fp v;
    v.d = x;
    return ((v.u >> 52) & 0x7ff) == 0x7ff && (v.u & 0xfffffffffffffULL) == 0;
}

int __rcc_signbit(double x) {
    union __rcc_fp v;
    v.d = x;
    return (int)(v.u >> 63);
}

int __rcc_fpclassify(double x) {
    union __rcc_fp v;
    int e;
    v.d = x;
    e = (int)((v.u >> 52) & 0x7ff);
    if (e == 0x7ff) {
        if ((v.u & 0xfffffffffffffULL) != 0) return 0;
        return 1;
    }
    if (e == 0) {
        if ((v.u & 0xfffffffffffffULL) == 0) return 2;
        return 3;
    }
    return 4;
}

/* ------------------------------------------------------------------ */
/* libm: the functions whose absence broke ordinary numeric code      */
/* ------------------------------------------------------------------ */

double log10(double x) {
    return log(x) * 0.43429448190325182765;
}

double log2(double x) {
    return log(x) * 1.44269504088896340736;
}

double exp2(double x) {
    return exp(x * 0.69314718055994530942);
}

double ldexp(double x, int n) {
    if (n > 4096) n = 4096;
    if (n < -4096) n = -4096;
    while (n >= 64) {
        x = x * 1.8446744073709552e19;
        n = n - 64;
    }
    while (n <= -64) {
        x = x / 1.8446744073709552e19;
        n = n + 64;
    }
    while (n > 0) {
        x = x * 2.0;
        n = n - 1;
    }
    while (n < 0) {
        x = x * 0.5;
        n = n + 1;
    }
    return x;
}

double scalbn(double x, int n) {
    return ldexp(x, n);
}

double scalbln(double x, long n) {
    return ldexp(x, (int)n);
}

double frexp(double x, int *e) {
    int n = 0;
    double m = x;
    if (x == 0.0 || __rcc_isnan(x) || __rcc_isinf(x)) {
        *e = 0;
        return x;
    }
    while (m >= 1.0) {
        m = m * 0.5;
        n = n + 1;
    }
    while (m < 0.5) {
        m = m * 2.0;
        n = n - 1;
    }
    *e = n;
    return m;
}

double modf(double x, double *ip) {
    double t = __rcc_trunc(x);
    *ip = t;
    return x - t;
}

double hypot(double x, double y) {
    double a = fabs(x);
    double b = fabs(y);
    double t;
    if (__rcc_isnan(a) || __rcc_isnan(b)) return __rcc_nan_of(0);
    if (__rcc_isinf(a) || __rcc_isinf(b)) return __rcc_inf_of(0);
    if (a < b) {
        t = a;
        a = b;
        b = t;
    }
    if (a == 0.0) return 0.0;
    t = b / a;
    return a * sqrt(1.0 + t * t);
}

double cbrt(double x) {
    int neg = 0;
    double r;
    int i;
    if (x == 0.0) return 0.0;
    if (__rcc_isnan(x)) return __rcc_nan_of(0);
    if (__rcc_isinf(x)) return x;
    if (x < 0.0) {
        neg = 1;
        x = -x;
    }
    r = exp(log(x) / 3.0);
    for (i = 0; i < 4; i = i + 1) {
        r = (2.0 * r + x / (r * r)) / 3.0;
    }
    return neg ? -r : r;
}

double fmax(double x, double y) {
    if (__rcc_isnan(x)) return y;
    if (__rcc_isnan(y)) return x;
    return x > y ? x : y;
}

double fmin(double x, double y) {
    if (__rcc_isnan(x)) return y;
    if (__rcc_isnan(y)) return x;
    return x < y ? x : y;
}

double fdim(double x, double y) {
    if (__rcc_isnan(x) || __rcc_isnan(y)) return __rcc_nan_of(0);
    return x > y ? x - y : 0.0;
}

double copysign(double x, double y) {
    double a = fabs(x);
    return __rcc_signbit(y) ? -a : a;
}

static int __rcc_is_even(double v) {
    double t = __rcc_trunc(v);
    double h = t * 0.5;
    return __rcc_trunc(h) == h;
}

double rint(double x) {
    double f;
    double d;
    if (__rcc_isnan(x) || __rcc_isinf(x)) return x;
    f = floor(x);
    d = x - f;
    if (d < 0.5) return f;
    if (d > 0.5) return f + 1.0;
    if (__rcc_is_even(f)) return f;
    return f + 1.0;
}

double nearbyint(double x) {
    return rint(x);
}

double nextafter(double x, double y) {
    int e = 0;
    double ulp;
    if (__rcc_isnan(x) || __rcc_isnan(y)) return __rcc_nan_of(0);
    if (x == y) return y;
    if (x == 0.0) {
        return y > 0.0 ? 4.94065645841246544177e-324 : -4.94065645841246544177e-324;
    }
    frexp(x, &e);
    ulp = ldexp(1.0, e - 53);
    return y > x ? x + ulp : x - ulp;
}

double remainder(double x, double y) {
    double r;
    if (y == 0.0) return __rcc_nan_of(0);
    r = fmod(x, y);
    if (fabs(r) > fabs(y) * 0.5) {
        if (r > 0.0) r = r - fabs(y);
        else r = r + fabs(y);
    }
    return r;
}

/* ------------------------------------------------------------------ */
/* string.h extras                                                    */
/* ------------------------------------------------------------------ */

unsigned long strspn(char *s, char *accept) {
    unsigned long n = 0;
    while (s[n] != 0) {
        int hit = 0;
        int k = 0;
        while (accept[k] != 0) {
            if (s[n] == accept[k]) hit = 1;
            k = k + 1;
        }
        if (!hit) return n;
        n = n + 1;
    }
    return n;
}

unsigned long strcspn(char *s, char *reject) {
    unsigned long n = 0;
    while (s[n] != 0) {
        int k = 0;
        while (reject[k] != 0) {
            if (s[n] == reject[k]) return n;
            k = k + 1;
        }
        n = n + 1;
    }
    return n;
}

char *strpbrk(char *s, char *accept) {
    unsigned long n = strcspn(s, accept);
    if (s[n] == 0) return 0;
    return s + n;
}

int strcoll(char *a, char *b) {
    return strcmp(a, b);
}

int strcasecmp(char *a, char *b) {
    unsigned long i = 0;
    while (a[i] != 0 && b[i] != 0) {
        int ca = (int)(unsigned char)a[i];
        int cb = (int)(unsigned char)b[i];
        if (ca >= 'A' && ca <= 'Z') ca = ca + 32;
        if (cb >= 'A' && cb <= 'Z') cb = cb + 32;
        if (ca != cb) return ca - cb;
        i = i + 1;
    }
    return (int)(unsigned char)a[i] - (int)(unsigned char)b[i];
}

int strncasecmp(char *a, char *b, unsigned long n) {
    unsigned long i = 0;
    while (i < n && a[i] != 0 && b[i] != 0) {
        int ca = (int)(unsigned char)a[i];
        int cb = (int)(unsigned char)b[i];
        if (ca >= 'A' && ca <= 'Z') ca = ca + 32;
        if (cb >= 'A' && cb <= 'Z') cb = cb + 32;
        if (ca != cb) return ca - cb;
        i = i + 1;
    }
    if (i == n) return 0;
    return (int)(unsigned char)a[i] - (int)(unsigned char)b[i];
}

/* ------------------------------------------------------------------ */
/* stdlib.h extras                                                    */
/* ------------------------------------------------------------------ */

unsigned long strnlen(char *s, unsigned long maxlen) {
    unsigned long n = 0;
    while (n < maxlen && s[n] != 0) n = n + 1;
    return n;
}

div_t div(int a, int b) {
    div_t r;
    r.quot = a / b;
    r.rem = a % b;
    return r;
}

ldiv_t ldiv(long long a, long long b) {
    ldiv_t r;
    r.quot = a / b;
    r.rem = a % b;
    return r;
}

lldiv_t lldiv(long long a, long long b) {
    lldiv_t r;
    r.quot = a / b;
    r.rem = a % b;
    return r;
}

long long llabs(long long x) {
    if (x < 0) return -x;
    return x;
}

long long atoll(char *s) {
    return (long long)strtoll(s, 0, 10);
}

float strtof(char *s, char **end) {
    return (float)strtod(s, end);
}

long double strtold(char *s, char **end) {
    return (long double)strtod(s, end);
}

/* ------------------------------------------------------------------ */
/* ctype.h extras                                                     */
/* ------------------------------------------------------------------ */

int isxdigit(int c) {
    if (c >= '0' && c <= '9') return 1;
    if (c >= 'a' && c <= 'f') return 1;
    if (c >= 'A' && c <= 'F') return 1;
    return 0;
}

int isblank(int c) {
    return c == ' ' || c == '\t';
}

int iscntrl(int c) {
    if (c >= 0 && c < 32) return 1;
    return c == 127;
}

int isgraph(int c) {
    return c > 32 && c < 127;
}

int isalpha(int c) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z');
}

int isdigit(int c) {
    return c >= '0' && c <= '9';
}

int isalnum(int c) {
    return isalpha(c) || isdigit(c);
}

int isspace(int c) {
    if (c == ' ' || c == '\t') return 1;
    if (c == '\n' || c == '\v') return 1;
    return c == '\f' || c == '\r';
}

int isupper(int c) {
    return c >= 'A' && c <= 'Z';
}

int islower(int c) {
    return c >= 'a' && c <= 'z';
}

int isprint(int c) {
    return c >= 32 && c < 127;
}

int ispunct(int c) {
    if (isgraph(c) == 0) return 0;
    return isalnum(c) == 0;
}

int toupper(int c) {
    if (c >= 'a' && c <= 'z') return c - 32;
    return c;
}

int tolower(int c) {
    if (c >= 'A' && c <= 'Z') return c + 32;
    return c;
}

/* ------------------------------------------------------------------ */
/* time.h: calendar arithmetic in UTC                                 */
/* ------------------------------------------------------------------ */

static long __rcc_floor_div(long a, long b) {
    long q = a / b;
    if (a % b != 0 && ((a < 0) != (b < 0))) q = q - 1;
    return q;
}

static void __rcc_civil_from_days(long z, int *py, int *pm, int *pd) {
    long era;
    long doe;
    long yoe;
    long y;
    long doy;
    long mp;
    long d;
    long m;
    z = z + 719468;
    era = __rcc_floor_div(z, 146097);
    doe = z - era * 146097;
    yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    y = yoe + era * 400;
    doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    mp = (5 * doy + 2) / 153;
    d = doy - (153 * mp + 2) / 5 + 1;
    m = mp < 10 ? mp + 3 : mp - 9;
    *py = (int)(y + (m <= 2));
    *pm = (int)m;
    *pd = (int)d;
}

static long __rcc_days_from_civil(long y, long m, long d) {
    long era;
    long yoe;
    long doy;
    long doe;
    y = y - (m <= 2);
    era = __rcc_floor_div(y, 400);
    yoe = y - era * 400;
    doy = (153 * (m > 2 ? m - 3 : m + 9) + 2) / 5 + d - 1;
    doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return era * 146097 + doe - 719468;
}

static struct tm __rcc_tm_one;
static char __rcc_asctime_buf[32];

struct tm *gmtime(long long *t) {
    long secs = *t;
    long days = __rcc_floor_div(secs, 86400);
    long rem = secs - days * 86400;
    int y = 1970;
    int m = 1;
    int d = 1;
    long wd;
    __rcc_civil_from_days(days, &y, &m, &d);
    __rcc_tm_one.tm_hour = (int)(rem / 3600);
    __rcc_tm_one.tm_min = (int)((rem % 3600) / 60);
    __rcc_tm_one.tm_sec = (int)(rem % 60);
    __rcc_tm_one.tm_mday = d;
    __rcc_tm_one.tm_mon = m - 1;
    __rcc_tm_one.tm_year = y - 1900;
    wd = days + 4;
    wd = wd % 7;
    if (wd < 0) wd = wd + 7;
    __rcc_tm_one.tm_wday = (int)wd;
    __rcc_tm_one.tm_yday = (int)(days - __rcc_days_from_civil(y, 1, 1));
    __rcc_tm_one.tm_isdst = 0;
    return &__rcc_tm_one;
}

/* rcc has no timezone database: localtime is UTC and tm_isdst stays 0. */
struct tm *localtime(long long *t) {
    return gmtime(t);
}

long long mktime(struct tm *tm) {
    long days = __rcc_days_from_civil(tm->tm_year + 1900, tm->tm_mon + 1, tm->tm_mday);
    return days * 86400 + (long)tm->tm_hour * 3600 + (long)tm->tm_min * 60 + (long)tm->tm_sec;
}

double difftime(long long t1, long long t0) {
    return (double)(t1 - t0);
}

static unsigned long __rcc_str_put(char *buf, unsigned long cap, unsigned long pos, char c) {
    if (pos + 1 < cap) buf[pos] = c;
    return pos + 1;
}

static unsigned long __rcc_str_num(char *buf, unsigned long cap, unsigned long pos, long v, int width) {
    char tmp[24];
    int n = 0;
    unsigned long u;
    if (v < 0) {
        pos = __rcc_str_put(buf, cap, pos, '-');
        u = (unsigned long)(-v);
    } else {
        u = (unsigned long)v;
    }
    if (u == 0) {
        tmp[n] = '0';
        n = 1;
    }
    while (u > 0) {
        tmp[n] = (char)('0' + (int)(u % 10));
        u = u / 10;
        n = n + 1;
    }
    while (n < width) {
        pos = __rcc_str_put(buf, cap, pos, '0');
        width = width - 1;
    }
    while (n > 0) {
        n = n - 1;
        pos = __rcc_str_put(buf, cap, pos, tmp[n]);
    }
    return pos;
}

static char *__rcc_day_short[7] = {"Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"};
static char *__rcc_day_long[7] = {"Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"};
static char *__rcc_mon_short[12] = {"Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"};
static char *__rcc_mon_long[12] = {"January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"};

static unsigned long __rcc_str_text(char *buf, unsigned long cap, unsigned long pos, char *s) {
    int i = 0;
    while (s[i] != 0) {
        pos = __rcc_str_put(buf, cap, pos, s[i]);
        i = i + 1;
    }
    return pos;
}

unsigned long strftime(char *buf, unsigned long cap, char *fmt, struct tm *tm) {
    unsigned long pos = 0;
    int i = 0;
    if (cap == 0) return 0;
    while (fmt[i] != 0) {
        if (fmt[i] != '%') {
            pos = __rcc_str_put(buf, cap, pos, fmt[i]);
            i = i + 1;
            continue;
        }
        i = i + 1;
        if (fmt[i] == 0) break;
        if (fmt[i] == 'Y') pos = __rcc_str_num(buf, cap, pos, tm->tm_year + 1900, 4);
        else if (fmt[i] == 'y') {
            int v = (tm->tm_year + 1900) % 100;
            if (v < 0) v = v + 100;
            pos = __rcc_str_num(buf, cap, pos, v, 2);
        } else if (fmt[i] == 'm') pos = __rcc_str_num(buf, cap, pos, tm->tm_mon + 1, 2);
        else if (fmt[i] == 'd') pos = __rcc_str_num(buf, cap, pos, tm->tm_mday, 2);
        else if (fmt[i] == 'e') {
            if (tm->tm_mday < 10) pos = __rcc_str_put(buf, cap, pos, ' ');
            pos = __rcc_str_num(buf, cap, pos, tm->tm_mday, 1);
        } else if (fmt[i] == 'H') pos = __rcc_str_num(buf, cap, pos, tm->tm_hour, 2);
        else if (fmt[i] == 'I') {
            int h = tm->tm_hour % 12;
            if (h == 0) h = 12;
            pos = __rcc_str_num(buf, cap, pos, h, 2);
        } else if (fmt[i] == 'M') pos = __rcc_str_num(buf, cap, pos, tm->tm_min, 2);
        else if (fmt[i] == 'S') pos = __rcc_str_num(buf, cap, pos, tm->tm_sec, 2);
        else if (fmt[i] == 'j') pos = __rcc_str_num(buf, cap, pos, tm->tm_yday + 1, 3);
        else if (fmt[i] == 'a') pos = __rcc_str_text(buf, cap, pos, __rcc_day_short[tm->tm_wday % 7]);
        else if (fmt[i] == 'A') pos = __rcc_str_text(buf, cap, pos, __rcc_day_long[tm->tm_wday % 7]);
        else if (fmt[i] == 'b') pos = __rcc_str_text(buf, cap, pos, __rcc_mon_short[tm->tm_mon % 12]);
        else if (fmt[i] == 'B') pos = __rcc_str_text(buf, cap, pos, __rcc_mon_long[tm->tm_mon % 12]);
        else if (fmt[i] == 'p') {
            if (tm->tm_hour < 12) pos = __rcc_str_text(buf, cap, pos, "AM");
            else pos = __rcc_str_text(buf, cap, pos, "PM");
        } else if (fmt[i] == 'Z') pos = __rcc_str_text(buf, cap, pos, "UTC");
        else if (fmt[i] == 'n') pos = __rcc_str_put(buf, cap, pos, '\n');
        else if (fmt[i] == 't') pos = __rcc_str_put(buf, cap, pos, '\t');
        else if (fmt[i] == '%') pos = __rcc_str_put(buf, cap, pos, '%');
        else {
            pos = __rcc_str_put(buf, cap, pos, '%');
            pos = __rcc_str_put(buf, cap, pos, fmt[i]);
        }
        i = i + 1;
    }
    if (pos < cap) buf[pos] = 0;
    else buf[cap - 1] = 0;
    return pos;
}

char *asctime(struct tm *tm) {
    int n = 0;
    int i;
    n = (int)__rcc_str_text(__rcc_asctime_buf, 32, 0, __rcc_day_short[tm->tm_wday % 7]);
    n = (int)__rcc_str_put(__rcc_asctime_buf, 32, (unsigned long)n, ' ');
    n = (int)__rcc_str_text(__rcc_asctime_buf, 32, (unsigned long)n, __rcc_mon_short[tm->tm_mon % 12]);
    n = (int)__rcc_str_put(__rcc_asctime_buf, 32, (unsigned long)n, ' ');
    if (tm->tm_mday < 10) n = (int)__rcc_str_put(__rcc_asctime_buf, 32, (unsigned long)n, ' ');
    n = (int)__rcc_str_num(__rcc_asctime_buf, 32, (unsigned long)n, tm->tm_mday, 1);
    n = (int)__rcc_str_put(__rcc_asctime_buf, 32, (unsigned long)n, ' ');
    n = (int)__rcc_str_num(__rcc_asctime_buf, 32, (unsigned long)n, tm->tm_hour, 2);
    n = (int)__rcc_str_put(__rcc_asctime_buf, 32, (unsigned long)n, ':');
    n = (int)__rcc_str_num(__rcc_asctime_buf, 32, (unsigned long)n, tm->tm_min, 2);
    n = (int)__rcc_str_put(__rcc_asctime_buf, 32, (unsigned long)n, ':');
    n = (int)__rcc_str_num(__rcc_asctime_buf, 32, (unsigned long)n, tm->tm_sec, 2);
    n = (int)__rcc_str_put(__rcc_asctime_buf, 32, (unsigned long)n, ' ');
    n = (int)__rcc_str_num(__rcc_asctime_buf, 32, (unsigned long)n, tm->tm_year + 1900, 4);
    for (i = n; i < 26; i = i + 1) __rcc_asctime_buf[i] = ' ';
    __rcc_asctime_buf[26] = '\n';
    __rcc_asctime_buf[27] = 0;
    return __rcc_asctime_buf;
}

char *ctime(long long *t) {
    return asctime(localtime(t));
}
"#;

/// One entry point of the hand-written assembly runtime, together with every
/// label it defines. The assembly is split at `.globl` so each wrapper can be
/// dropped separately: the printf and scanf shims alone drag the whole
/// formatter into every executable that never prints anything.
struct AsmChunk {
    section: String,
    text: String,
    names: Vec<String>,
}

fn is_section_directive(t: &str) -> bool {
    t.starts_with(".text")
        || t.starts_with(".data")
        || t.starts_with(".rodata")
        || t.starts_with(".bss")
        || t.starts_with(".tdata")
        || t.starts_with(".tbss")
        || t.starts_with(".section")
}

/// `name:` on a line of its own, i.e. a label rather than an instruction.
fn label_of(line: &str) -> Option<&str> {
    if line.starts_with(char::is_whitespace) {
        return None;
    }
    let idx = line.find(':')?;
    let name = &line[..idx];
    if name.is_empty() {
        return None;
    }
    let ok = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '$');
    if ok {
        Some(name)
    } else {
        None
    }
}

/// Split the assembly runtime into a preamble plus one chunk per `.globl`. The
/// preamble holds the section directives and the data definitions that come
/// before the first entry point, and is always kept.
fn split_asm(src: &str) -> (String, Vec<AsmChunk>) {
    let mut preamble = String::new();
    let mut chunks: Vec<AsmChunk> = Vec::new();
    let mut section = String::from(".text");
    for line in src.lines() {
        let t = line.trim_start();
        if is_section_directive(t) {
            section = t.to_string();
        }
        let global = t.starts_with(".globl ") || t.starts_with(".global ");
        if global {
            chunks.push(AsmChunk {
                section: section.clone(),
                text: String::new(),
                names: Vec::new(),
            });
        }
        if chunks.is_empty() {
            preamble.push_str(line);
            preamble.push('\n');
            continue;
        }
        let c = chunks.last_mut().unwrap();
        c.text.push_str(line);
        c.text.push('\n');
        if let Some(l) = label_of(line) {
            c.names.push(l.to_string());
        }
        if global {
            let n = t[7..]
                .trim()
                .split(|c: char| c == ',' || c.is_whitespace())
                .next()
                .unwrap_or("");
            if !n.is_empty() {
                c.names.push(n.to_string());
            }
        }
    }
    (preamble, chunks)
}

/// Keep only the assembly chunks reachable from `roots`, so an entry point the
/// program never names (say `scanf`) costs nothing. Chunks are matched by the
/// labels they define, and reachability follows the identifiers each chunk
/// mentions, which is enough for hand-written assembly that only calls and
/// loads named symbols.
fn pick_asm(src: &str, roots: &std::collections::BTreeSet<String>) -> String {
    let (preamble, chunks) = split_asm(src);
    let mut owner: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for (i, c) in chunks.iter().enumerate() {
        for n in &c.names {
            owner.insert(n.as_str(), i);
        }
    }
    let mut keep = vec![false; chunks.len()];
    let mut work: Vec<usize> = Vec::new();
    for (i, c) in chunks.iter().enumerate() {
        if c.names.iter().any(|n| roots.contains(n)) {
            work.push(i);
        }
    }
    while let Some(i) = work.pop() {
        if keep[i] {
            continue;
        }
        keep[i] = true;
        let text = chunks[i].text.clone();
        let mut tok = String::new();
        for ch in text.chars() {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
                tok.push(ch);
                continue;
            }
            if !tok.is_empty() {
                if let Some(j) = owner.get(tok.as_str()) {
                    if !keep[*j] {
                        work.push(*j);
                    }
                }
                tok.clear();
            }
        }
        if !tok.is_empty() {
            if let Some(j) = owner.get(tok.as_str()) {
                if !keep[*j] {
                    work.push(*j);
                }
            }
        }
    }
    let mut out = preamble;
    let mut current = String::new();
    for (i, c) in chunks.iter().enumerate() {
        if !keep[i] {
            continue;
        }
        if c.section != current {
            out.push_str(&c.section);
            out.push('\n');
            current = c.section.clone();
        }
        out.push_str(&c.text);
    }
    out
}

/// Compile and assemble the built-in runtime, returning object fragments.
///
/// `needed` names the symbols the caller's objects and crt0 refer to. When it is
/// given, the parsed C library is pruned to the functions and variables that are
/// actually reachable from those names, which keeps every produced executable
/// small; the pruned object is also cached on disk so a later build with the same
/// symbol set skips preprocess/parse/codegen/assemble entirely.
pub fn objects(
    abi: Abi,
    include_dirs: &[PathBuf],
    verbose: bool,
    needed: Option<&std::collections::BTreeSet<String>>,
) -> Result<Vec<Object>, String> {
    let mut out: Vec<Object> = Vec::new();

    // First pass over the assembly runtime: keep only the entry points the
    // translation units name, so a program that never prints does not drag in
    // the printf shim (and through it the formatter). The roots for the C
    // library are then taken from this selected crt0, not from the full one.
    let crt = match (&needed, abi) {
        (Some(n), Abi::SysV) => {
            let mut r = (*n).clone();
            r.insert("_start".to_string());
            let src = format!("{}\n{}", pick_asm(CRT_SYSV, &r), ATOMIC_SYSV_ASM);
            assembler::assemble(&src).map_err(|e| format!("runtime crt0: {}", e))?
        }
        (Some(n), Abi::Win64) => {
            let mut r = (*n).clone();
            r.insert("mainCRTStartup".to_string());
            let src = format!("{}\n{}", pick_asm(CRT_WIN, &r), ATOMIC_WIN64_ASM);
            assembler::assemble(&src).map_err(|e| format!("runtime crt0: {}", e))?
        }
        _ => match abi {
        Abi::SysV => {
            let src = format!("{}\n{}", CRT_SYSV, ATOMIC_SYSV_ASM);
            assembler::assemble(&src).map_err(|e| format!("runtime crt0: {}", e))?
        }
        Abi::Win64 => {
            let src = format!("{}\n{}", CRT_WIN, ATOMIC_WIN64_ASM);
            assembler::assemble(&src).map_err(|e| format!("runtime crt0: {}", e))?
        }
        Abi::A64 => a64::crt().map_err(|e| format!("runtime crt0 (a64): {}", e))?,
        Abi::Darwin => {
            let src = crt_macho_x64();
            assembler::assemble(&src).map_err(|e| format!("runtime crt0 (macho): {}", e))?
        }
        Abi::DarwinA64 => {
            a64::crt_sys(&a64::SYS_DARWIN).map_err(|e| format!("runtime crt0 (macho a64): {}", e))?
        }
        Abi::I386 => crate::x86::crt().map_err(|e| format!("runtime crt0 (i386): {}", e))?,
        Abi::Arm7 => crate::a32::crt().map_err(|e| format!("runtime crt0 (armv7): {}", e))?,
        Abi::Win32 => crate::x86::crt_win32().map_err(|e| format!("runtime crt0 (win32): {}", e))?,
        },
    };
    // Everything crt0 itself refers to is a root as well, otherwise a program
    // whose main never calls, say, exit() would lose the runtime startup path.
    let roots = match needed {
        Some(n) => {
            let mut set = n.clone();
            for f in crt.fixups.iter() {
                if !crt.labels.contains_key(&f.sym) {
                    set.insert(f.sym.clone());
                }
            }
            Some(set)
        }
        None => None,
    };
    out.push(crt);

    let src_hash = crate::rtcache::hash64(LIBC.as_bytes());
    let cached = match &roots {
        Some(set) => {
            let c = crate::rtcache::load(abi, src_hash, set);
            if c.is_some() && verbose {
                eprintln!("rcc: runtime libc from cache ({} symbols)", set.len());
            }
            c
        }
        None => None,
    };

    let obj = match cached {
        Some(o) => o,
        None => {
    let mut pp = Preprocessor::new(include_dirs.to_vec());
    // Only the x86-64 Unix backend saves xmm0..7 in crt, so %f really works
    // there
    if matches!(
        abi,
        Abi::SysV | Abi::Darwin | Abi::Win64 | Abi::A64 | Abi::DarwinA64
            | Abi::I386 | Abi::Arm7 | Abi::Win32
    ) {
        pp.define("__RCC_FLOAT__", "1");
    }
    // The %e/%f/%g half of the formatter is only built when the program can
    // reach it; `__rcc_pf_float` is a pseudo symbol the front end adds to the
    // needed set. Without it the runtime drops several kilobytes of code.
    let pf_float = match &roots {
        Some(set) => set.contains("__rcc_pf_float"),
        None => true,
    };
    if pf_float {
        pp.define("__RCC_PF_FLOAT__", "1");
    }
    if matches!(abi, Abi::Win64 | Abi::Win32) {
        pp.define("__RCC_WIN__", "1");
    }
    if abi == Abi::Win64 {
        // Win64's unique position-number argument passing layout (integers/floats share register positions, one argument per stack slot)
        pp.define("__RCC_WIN64__", "1");
    }
    if abi == Abi::SysV {
        // x86-64 Linux backend: enables the time/clock syscall wrappers.
        pp.define("__RCC_X64__", "1");
        // The ELF startup code provides the thread-local errno cell.
        pp.define("__RCC_ERRNO_TLS__", "1");
    }
    if matches!(abi, Abi::I386 | Abi::Win32) {
        pp.define("__RCC_I386__", "1");
    }
    if matches!(abi, Abi::I386 | Abi::Arm7) {
        pp.define("__RCC_ILP32__", "1");
    }
    if matches!(abi, Abi::Win64 | Abi::Win32 | Abi::I386 | Abi::Arm7) {
        // `long` is 32 bits wide on these targets, so the strto* family and the
        // formatter have to clamp to 32 bits instead of assuming LP64.
        pp.define("__RCC_LONG32__", "1");
    }
    let toks = pp
        .preprocess_str(LIBC, "<rcc-runtime>")
        .map_err(|e| format!("runtime libc (preprocess): {}", e))?;
    let mut prog = Parser::new(toks, abi, false)
        .runtime_lp64()
        .parse_program()
        .map_err(|e| format!("runtime libc (parse): {}", e))?;
    if let Some(set) = &roots {
        crate::rtcache::prune(&mut prog, set);
    }
    let built = if matches!(abi, Abi::I386 | Abi::Win32) {
        crate::codegen_386::Codegen386::new()
            .gen_program(&prog)
            .map_err(|e| format!("codegen (i386): {}", e))?
    } else if abi == Abi::Arm7 {
        crate::codegen_arm::CodegenArm::new()
            .gen_program(&prog)
            .map_err(|e| format!("runtime libc (codegen armv7): {}", e))?
    } else if abi == Abi::A64 || abi == Abi::DarwinA64 {
        CodegenA64::new()
            .gen_program(&prog)
            .map_err(|e| format!("runtime libc (codegen a64): {}", e))?
    } else {
        let asm = Codegen::new(abi)
            .gen_program(&prog)
            .map_err(|e| format!("runtime libc (codegen): {}", e))?;
        if verbose {
            eprintln!("--- builtin libc asm ---\n{}", asm);
        }
        assembler::assemble(&asm).map_err(|e| format!("runtime libc (assemble): {}", e))?
    };
    if let Some(set) = &roots {
        crate::rtcache::store(abi, src_hash, set, &built);
    }
    built
        }
    };

    // The C library calls back into the assembly runtime for a handful of entry
    // points (std handles, errno, ...). With the pruned library in hand, select
    // the assembly chunks again using those calls as extra roots, then swap the
    // fully assembled crt0 for the selected one: a program that never prints
    // must not carry the printf shim.
    let full = out.remove(0);
    let crt = match (&roots, abi) {
        (Some(set), Abi::SysV) => {
            let mut extra = set.clone();
            for f in obj.fixups.iter() {
                if !obj.labels.contains_key(&f.sym) {
                    extra.insert(f.sym.clone());
                }
            }
            extra.insert("_start".to_string());
            let src = format!("{}\n{}", pick_asm(CRT_SYSV, &extra), ATOMIC_SYSV_ASM);
            assembler::assemble(&src).map_err(|e| format!("runtime crt0: {}", e))?
        }
        (Some(set), Abi::Win64) => {
            let mut extra = set.clone();
            for f in obj.fixups.iter() {
                if !obj.labels.contains_key(&f.sym) {
                    extra.insert(f.sym.clone());
                }
            }
            extra.insert("mainCRTStartup".to_string());
            if verbose {
                eprintln!("rcc: runtime crt0 pruned to {} entry points", extra.len());
            }
            let src = format!("{}\n{}", pick_asm(CRT_WIN, &extra), ATOMIC_WIN64_ASM);
            assembler::assemble(&src).map_err(|e| format!("runtime crt0: {}", e))?
        }
        _ => full,
    };
    out.push(crt);
    out.push(obj);
    Ok(out)
}

/// Helpers the compiler emits calls to. A dynamically linked program takes its
const HELPERS_SYSV: &str = r#"
struct rcc_dr { unsigned long qh; unsigned long ql; unsigned long rh; unsigned long rl; };

long write(int fd, char *buf, unsigned long n);
void _exit(int code);

void __rcc_divzero(void) {
    write(2, "rcc: division by zero\n", 22);
    _exit(131);
}

static void __rcc_neg128(unsigned long *hi, unsigned long *lo) {
    unsigned long l = ~(*lo) + 1;
    *hi = ~(*hi) + ((l == 0) ? 1UL : 0UL);
    *lo = l;
}

struct rcc_dr __rcc_udiv128(unsigned long nh, unsigned long nl, unsigned long dh, unsigned long dl) {
    struct rcc_dr r;
    unsigned long rhi = 0, rlo = 0, qhi = 0, qlo = 0;
    int i;
    if (dh == 0 && dl == 0) { __rcc_divzero(); }
    for (i = 127; i >= 0; i--) {
        unsigned long nbit = (nh >> 63) & 1;
        nh = (nh << 1) | (nl >> 63);
        nl = nl << 1;
        unsigned long rc = rlo >> 63;
        rlo = rlo << 1;
        rhi = (rhi << 1) | rc;
        rlo = rlo | nbit;
        if (rhi > dh || (rhi == dh && rlo >= dl)) {
            unsigned long slo = rlo;
            rlo = slo - dl;
            unsigned long bor = (rlo > slo) ? 1UL : 0UL;
            rhi = rhi - dh - bor;
            if (i >= 64) { qhi |= (1UL << (i - 64)); } else { qlo |= (1UL << i); }
        }
    }
    r.qh = qhi;
    r.ql = qlo;
    r.rh = rhi;
    r.rl = rlo;
    return r;
}

struct rcc_dr __rcc_sdiv128(unsigned long nh, unsigned long nl, unsigned long dh, unsigned long dl) {
    int an = (nh >> 63) & 1;
    int bn = (dh >> 63) & 1;
    if (an) { __rcc_neg128(&nh, &nl); }
    if (bn) { __rcc_neg128(&dh, &dl); }
    struct rcc_dr r = __rcc_udiv128(nh, nl, dh, dl);
    if (an ^ bn) { __rcc_neg128(&r.qh, &r.ql); }
    if (an) { __rcc_neg128(&r.rh, &r.rl); }
    return r;
}

int __rcc_popcount(unsigned long x) {
    int n = 0;
    while (x) {
        n = n + 1;
        x = x & (x - 1);
    }
    return n;
}

int __cxa_atexit(void (*fn)(void *), void *arg, void *dso);

static void (*__rcc_atexit_fn[64])(void);
static int __rcc_atexit_count = 0;
static int __rcc_atexit_registered = 0;

static void __rcc_atexit_run(void *unused) {
    int i = __rcc_atexit_count;
    while (i > 0) {
        i = i - 1;
        __rcc_atexit_fn[i]();
    }
}

int atexit(void (*fn)(void)) {
    if (__rcc_atexit_count >= 64) { return -1; }
    __rcc_atexit_fn[__rcc_atexit_count] = fn;
    __rcc_atexit_count = __rcc_atexit_count + 1;
    if (!__rcc_atexit_registered) {
        __rcc_atexit_registered = 1;
        __cxa_atexit(__rcc_atexit_run, (void *)0, (void *)0);
    }
    return 0;
}
"#;

const HELPERS_SYSV_ASM: &str = r#"
.globl __rcc_vla
__rcc_vla:
  push %rbp
  mov %rsp, %rbp
  mov %rdi, %rax
  add $15, %rax
  and $-16, %rax
  sub %rax, %rsp
  mov %rsp, %rax
  leave
  ret
"#;

/// x86-64 atomics for <stdatomic.h>.  Every read-modify-write is a locked
/// compare-and-swap loop, so the operations stay atomic between threads without
/// needing a library.  The 32-bit variants work on `int`/`unsigned` objects and
/// the 64-bit ones on `long`/pointers.
const ATOMIC_SYSV_ASM: &str = r#"
.text
.globl __rcc_atomic_add64
__rcc_atomic_add64:
  mov (%rdi), %rax
.Latom_a64:
  mov %rax, %rdx
  add %rsi, %rdx
  lock cmpxchg %rdx, (%rdi)
  jne .Latom_a64
  ret

.globl __rcc_atomic_add32
__rcc_atomic_add32:
  mov (%rdi), %eax
.Latom_a32:
  mov %eax, %edx
  add %esi, %edx
  lock cmpxchg %edx, (%rdi)
  jne .Latom_a32
  ret

.globl __rcc_atomic_sub64
__rcc_atomic_sub64:
  mov (%rdi), %rax
.Latom_s64:
  mov %rax, %rdx
  sub %rsi, %rdx
  lock cmpxchg %rdx, (%rdi)
  jne .Latom_s64
  ret

.globl __rcc_atomic_sub32
__rcc_atomic_sub32:
  mov (%rdi), %eax
.Latom_s32:
  mov %eax, %edx
  sub %esi, %edx
  lock cmpxchg %edx, (%rdi)
  jne .Latom_s32
  ret

.globl __rcc_atomic_or64
__rcc_atomic_or64:
  mov (%rdi), %rax
.Latom_o64:
  mov %rax, %rdx
  or %rsi, %rdx
  lock cmpxchg %rdx, (%rdi)
  jne .Latom_o64
  ret

.globl __rcc_atomic_or32
__rcc_atomic_or32:
  mov (%rdi), %eax
.Latom_o32:
  mov %eax, %edx
  or %esi, %edx
  lock cmpxchg %edx, (%rdi)
  jne .Latom_o32
  ret

.globl __rcc_atomic_and64
__rcc_atomic_and64:
  mov (%rdi), %rax
.Latom_n64:
  mov %rax, %rdx
  and %rsi, %rdx
  lock cmpxchg %rdx, (%rdi)
  jne .Latom_n64
  ret

.globl __rcc_atomic_and32
__rcc_atomic_and32:
  mov (%rdi), %eax
.Latom_n32:
  mov %eax, %edx
  and %esi, %edx
  lock cmpxchg %edx, (%rdi)
  jne .Latom_n32
  ret

.globl __rcc_atomic_xor64
__rcc_atomic_xor64:
  mov (%rdi), %rax
.Latom_x64:
  mov %rax, %rdx
  xor %rsi, %rdx
  lock cmpxchg %rdx, (%rdi)
  jne .Latom_x64
  ret

.globl __rcc_atomic_xor32
__rcc_atomic_xor32:
  mov (%rdi), %eax
.Latom_x32:
  mov %eax, %edx
  xor %esi, %edx
  lock cmpxchg %edx, (%rdi)
  jne .Latom_x32
  ret

.globl __rcc_atomic_xchg64
__rcc_atomic_xchg64:
  mov %rsi, %rax
  lock xchg %rax, (%rdi)
  ret

.globl __rcc_atomic_xchg32
__rcc_atomic_xchg32:
  mov %esi, %eax
  lock xchg %eax, (%rdi)
  ret

.globl __rcc_atomic_cas64
__rcc_atomic_cas64:
  mov (%rsi), %rax
  lock cmpxchg %rdx, (%rdi)
  je .Latom_c64
  mov %rax, (%rsi)
  xor %eax, %eax
  ret
.Latom_c64:
  mov $1, %eax
  ret

.globl __rcc_atomic_cas32
__rcc_atomic_cas32:
  mov (%rsi), %eax
  lock cmpxchg %edx, (%rdi)
  je .Latom_c32
  mov %eax, (%rsi)
  xor %eax, %eax
  ret
.Latom_c32:
  mov $1, %eax
  ret

.globl __rcc_atomic_fence
__rcc_atomic_fence:
  mfence
  ret
"#;

/// The same atomic operations for the Windows x64 calling convention: the
/// pointer arrives in %rcx, the value in %rdx and the replacement value in %r8.
/// Only volatile registers are touched, so no save area is needed either.
const ATOMIC_WIN64_ASM: &str = r#"
.text
.globl __rcc_atomic_add64
__rcc_atomic_add64:
  mov (%rcx), %rax
.Lwatom_a64:
  mov %rax, %r9
  add %rdx, %r9
  lock cmpxchg %r9, (%rcx)
  jne .Lwatom_a64
  ret

.globl __rcc_atomic_add32
__rcc_atomic_add32:
  mov (%rcx), %eax
.Lwatom_a32:
  mov %eax, %r9d
  add %edx, %r9d
  lock cmpxchg %r9d, (%rcx)
  jne .Lwatom_a32
  ret

.globl __rcc_atomic_sub64
__rcc_atomic_sub64:
  mov (%rcx), %rax
.Lwatom_s64:
  mov %rax, %r9
  sub %rdx, %r9
  lock cmpxchg %r9, (%rcx)
  jne .Lwatom_s64
  ret

.globl __rcc_atomic_sub32
__rcc_atomic_sub32:
  mov (%rcx), %eax
.Lwatom_s32:
  mov %eax, %r9d
  sub %edx, %r9d
  lock cmpxchg %r9d, (%rcx)
  jne .Lwatom_s32
  ret

.globl __rcc_atomic_or64
__rcc_atomic_or64:
  mov (%rcx), %rax
.Lwatom_o64:
  mov %rax, %r9
  or %rdx, %r9
  lock cmpxchg %r9, (%rcx)
  jne .Lwatom_o64
  ret

.globl __rcc_atomic_or32
__rcc_atomic_or32:
  mov (%rcx), %eax
.Lwatom_o32:
  mov %eax, %r9d
  or %edx, %r9d
  lock cmpxchg %r9d, (%rcx)
  jne .Lwatom_o32
  ret

.globl __rcc_atomic_and64
__rcc_atomic_and64:
  mov (%rcx), %rax
.Lwatom_n64:
  mov %rax, %r9
  and %rdx, %r9
  lock cmpxchg %r9, (%rcx)
  jne .Lwatom_n64
  ret

.globl __rcc_atomic_and32
__rcc_atomic_and32:
  mov (%rcx), %eax
.Lwatom_n32:
  mov %eax, %r9d
  and %edx, %r9d
  lock cmpxchg %r9d, (%rcx)
  jne .Lwatom_n32
  ret

.globl __rcc_atomic_xor64
__rcc_atomic_xor64:
  mov (%rcx), %rax
.Lwatom_x64:
  mov %rax, %r9
  xor %rdx, %r9
  lock cmpxchg %r9, (%rcx)
  jne .Lwatom_x64
  ret

.globl __rcc_atomic_xor32
__rcc_atomic_xor32:
  mov (%rcx), %eax
.Lwatom_x32:
  mov %eax, %r9d
  xor %edx, %r9d
  lock cmpxchg %r9d, (%rcx)
  jne .Lwatom_x32
  ret

.globl __rcc_atomic_xchg64
__rcc_atomic_xchg64:
  mov %rdx, %rax
  lock xchg %rax, (%rcx)
  ret

.globl __rcc_atomic_xchg32
__rcc_atomic_xchg32:
  mov %edx, %eax
  lock xchg %eax, (%rcx)
  ret

.globl __rcc_atomic_cas64
__rcc_atomic_cas64:
  mov (%rdx), %rax
  lock cmpxchg %r8, (%rcx)
  je .Lwatom_c64
  mov %rax, (%rdx)
  xor %eax, %eax
  ret
.Lwatom_c64:
  mov $1, %eax
  ret

.globl __rcc_atomic_cas32
__rcc_atomic_cas32:
  mov (%rdx), %eax
  lock cmpxchg %r8d, (%rcx)
  je .Lwatom_c32
  mov %eax, (%rdx)
  xor %eax, %eax
  ret
.Lwatom_c32:
  mov $1, %eax
  ret

.globl __rcc_atomic_fence
__rcc_atomic_fence:
  mfence
  ret
"#;

/// Object fragments for a dynamically linked SysV program: the codegen helper
/// routines only, no C library.
pub fn helpers(abi: Abi) -> Result<Vec<Object>, String> {    if abi != Abi::SysV {
        return Ok(Vec::new());
    }
    let toks = Preprocessor::new(Vec::new())
        .preprocess_str(HELPERS_SYSV, "<rcc-helpers>")
        .map_err(|e| format!("runtime helpers (preprocess): {}", e))?;
    let prog = Parser::new(toks, abi, false)
        .runtime_lp64()
        .parse_program()
        .map_err(|e| format!("runtime helpers (parse): {}", e))?;
    let asm = Codegen::new(abi)
        .gen_program(&prog)
        .map_err(|e| format!("runtime helpers (codegen): {}", e))?;
    let c = assembler::assemble(&asm).map_err(|e| format!("runtime helpers (assemble): {}", e))?;
    let v = assembler::assemble(HELPERS_SYSV_ASM)
        .map_err(|e| format!("runtime helpers (assemble vla): {}", e))?;
    let a = assembler::assemble(ATOMIC_SYSV_ASM)
        .map_err(|e| format!("runtime helpers (assemble atomics): {}", e))?;
    Ok(vec![c, v, a])
}

/// The atomic helpers without their `.globl` lines: a `-c` object that uses
/// <stdatomic.h> carries its own local copy, so an outside linker can resolve
/// the calls and two such objects never clash.
pub fn atomic_asm_local(abi: Abi) -> String {
    let src = if abi == Abi::Win64 {
        ATOMIC_WIN64_ASM
    } else {
        ATOMIC_SYSV_ASM
    };
    src.lines()
        .filter(|l| !l.starts_with(".globl __rcc_atomic_"))
        .collect::<Vec<&str>>()
        .join("\n")
}
