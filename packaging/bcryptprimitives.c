/*
 * bcryptprimitives.dll shim for wine 6.0.
 *
 * wine 6.0 does not ship bcryptprimitives.dll and its msvcrt does not forward
 * ProcessPrng, so a rustc-built PE exits silently with code 53. This shim
 * exports ProcessPrng and fills the buffer with a xorshift64 stream; it is a
 * runtime placeholder only, not a cryptographic RNG. On real Windows the system
 * bcryptprimitives.dll in System32 is used instead.
 *
 * Build:
 *   x86_64-w64-mingw32-gcc -shared -O2 -s -static \
 *       -o target/x86_64-pc-windows-gnu/release/bcryptprimitives.dll \
 *       packaging/bcryptprimitives.c
 *   i686-w64-mingw32-gcc -shared -O2 -s -static -Wl,--kill-at \
 *       -o target/i686-pc-windows-gnu/release/bcryptprimitives.dll \
 *       packaging/bcryptprimitives.c
 */
#include <windows.h>

static ULONGLONG state = 0x123456789ABCDEF0ULL;

BOOLEAN WINAPI ProcessPrng(BYTE *pbBuffer, SIZE_T cbBuffer)
{
    SIZE_T i;
    if (pbBuffer == NULL)
        return FALSE;
    for (i = 0; i < cbBuffer; i++) {
        ULONGLONG x = state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        state = x;
        pbBuffer[i] = (BYTE)(x >> 56);
    }
    return TRUE;
}
