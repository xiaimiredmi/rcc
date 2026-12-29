#ifndef _RCC_WINDOWS_H
#define _RCC_WINDOWS_H

/* A small Win32 surface: types, window classes, the message loop and enough of
   GDI to paint text and lines. Everything declared here is imported by the
   linker from kernel32.dll, user32.dll or gdi32.dll, so a program that only
   includes this header builds with
       rcc --target=windows app.c -o app.exe
   and needs no SDK, no import library and no second compiler.
   Not here: COM, controls, resources, Unicode wide-entry variants. */

#define WINAPI
#define CALLBACK
#define CONST const

typedef unsigned char BYTE;
typedef unsigned short WORD;
typedef unsigned int UINT;
typedef unsigned long DWORD;
typedef long LONG;
typedef int BOOL;
typedef unsigned long long WPARAM;
typedef long long LPARAM;
typedef long long LRESULT;
typedef unsigned long long UINT_PTR;
typedef long long LONG_PTR;
typedef long long INT_PTR;

typedef void *HANDLE;
typedef void *HWND;
typedef void *HINSTANCE;
typedef void *HICON;
typedef void *HCURSOR;
typedef void *HBRUSH;
typedef void *HMENU;
typedef void *HDC;
typedef void *HBITMAP;
typedef void *HFONT;
typedef void *HGDIOBJ;

typedef const char *LPCSTR;
typedef char *LPSTR;
typedef LPCSTR PCSTR;

typedef LRESULT (*WNDPROC)(HWND, UINT, WPARAM, LPARAM);

typedef struct tagPOINT {
    LONG x;
    LONG y;
} POINT;

typedef struct tagRECT {
    LONG left;
    LONG top;
    LONG right;
    LONG bottom;
} RECT;

typedef struct tagWNDCLASSA {
    UINT style;
    WNDPROC lpfnWndProc;
    int cbClsExtra;
    int cbWndExtra;
    HINSTANCE hInstance;
    HICON hIcon;
    HCURSOR hCursor;
    HBRUSH hbrBackground;
    LPCSTR lpszMenuName;
    LPCSTR lpszClassName;
} WNDCLASSA;

typedef struct tagMSG {
    HWND hwnd;
    UINT message;
    WPARAM wParam;
    LPARAM lParam;
    DWORD time;
    POINT pt;
} MSG;

typedef struct tagBITMAPINFOHEADER {
    DWORD biSize;
    LONG biWidth;
    LONG biHeight;
    WORD biPlanes;
    WORD biBitCount;
    DWORD biCompression;
    DWORD biSizeImage;
    LONG biXPelsPerMeter;
    LONG biYPelsPerMeter;
    DWORD biClrUsed;
    DWORD biClrImportant;
} BITMAPINFOHEADER;

typedef struct tagBITMAPINFO {
    BITMAPINFOHEADER bmiHeader;
    DWORD bmiColors[1];
} BITMAPINFO;

typedef struct tagPAINTSTRUCT {
    HDC hdc;
    BOOL fErase;
    RECT rcPaint;
    BOOL fRestore;
    BOOL fIncUpdate;
    BYTE rgbReserved[32];
} PAINTSTRUCT;

#define TRUE 1
#define FALSE 0
#define NULL 0

#define CW_USEDEFAULT ((int)0x80000000)

#define WS_OVERLAPPED 0x00000000L
#define WS_CAPTION 0x00C00000L
#define WS_SYSMENU 0x00080000L
#define WS_THICKFRAME 0x00040000L
#define WS_MINIMIZEBOX 0x00020000L
#define WS_MAXIMIZEBOX 0x00010000L
#define WS_OVERLAPPEDWINDOW (WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)

#define SW_HIDE 0
#define SW_SHOWNORMAL 1
#define SW_SHOW 5

#define CS_VREDRAW 0x0001
#define CS_HREDRAW 0x0002
#define CS_OWNDC 0x0020

#define COLOR_WINDOW 5
#define IDC_ARROW 32512
#define IDI_APPLICATION 32512

#define SM_CXSCREEN 0
#define SM_CYSCREEN 1

#define WM_NULL 0x0000
#define WM_CREATE 0x0001
#define WM_DESTROY 0x0002
#define WM_SIZE 0x0005
#define WM_CLOSE 0x0010
#define WM_PAINT 0x000F
#define WM_QUIT 0x0012
#define WM_TIMER 0x0113
#define WM_KEYDOWN 0x0100
#define WM_KEYUP 0x0101
#define WM_CHAR 0x0102
#define WM_MOUSEMOVE 0x0200
#define WM_LBUTTONDOWN 0x0201
#define WM_LBUTTONUP 0x0202
#define WM_RBUTTONDOWN 0x0204
#define WM_RBUTTONUP 0x0205
#define WM_COMMAND 0x0111
#define WM_ACTIVATE 0x0006
#define WM_SETFOCUS 0x0007
#define WM_KILLFOCUS 0x0008

#define PM_REMOVE 0x0001
#define PM_NOREMOVE 0x0000

#define BI_RGB 0
#define DIB_RGB_COLORS 0
#define SRCCOPY 0x00CC0020L
#define COLORONCOLOR 3

#define VK_BACK 0x08
#define VK_TAB 0x09
#define VK_RETURN 0x0D
#define VK_SHIFT 0x10
#define VK_CONTROL 0x11
#define VK_ESCAPE 0x1B
#define VK_SPACE 0x20
#define VK_PRIOR 0x21
#define VK_NEXT 0x22
#define VK_END 0x23
#define VK_HOME 0x24
#define VK_LEFT 0x25
#define VK_UP 0x26
#define VK_RIGHT 0x27
#define VK_DOWN 0x28
#define VK_0 0x30
#define VK_1 0x31
#define VK_2 0x32
#define VK_3 0x33
#define VK_4 0x34
#define VK_5 0x35
#define VK_6 0x36
#define VK_7 0x37
#define VK_8 0x38
#define VK_9 0x39
#define VK_A 0x41
#define VK_D 0x44
#define VK_E 0x45
#define VK_F 0x46
#define VK_Q 0x51
#define VK_R 0x52
#define VK_S 0x53
#define VK_W 0x57
#define VK_Z 0x5A

#define MB_OK 0x00000000L
#define MB_ICONERROR 0x00000010L
#define MB_ICONQUESTION 0x00000020L
#define MB_ICONWARNING 0x00000030L
#define MB_ICONINFORMATION 0x00000040L

#define DT_LEFT 0x0000
#define DT_CENTER 0x0001
#define DT_RIGHT 0x0002
#define DT_VCENTER 0x0004
#define DT_SINGLELINE 0x0020

#define TRANSPARENT 1
#define OPAQUE 2
#define BLACKNESS 0x00000042
#define WHITENESS 0x00FF0062

/* kernel32 */
HINSTANCE GetModuleHandleA(LPCSTR name);
HINSTANCE LoadLibraryA(LPCSTR name);
void *GetProcAddress(HINSTANCE mod, LPCSTR name);
BOOL FreeLibrary(HINSTANCE mod);
int MultiByteToWideChar(UINT cp, DWORD flags, LPCSTR s, int n, unsigned short *out, int outn);
void Sleep(DWORD ms);
DWORD GetTickCount(void);
unsigned long long GetTickCount64(void);
BOOL QueryPerformanceCounter(LONG_PTR *out);
BOOL QueryPerformanceFrequency(LONG_PTR *out);

/* user32 */
int MessageBoxA(HWND hwnd, LPCSTR text, LPCSTR caption, UINT type);
BOOL MessageBeep(UINT type);
unsigned short RegisterClassA(const WNDCLASSA *cls);
HWND CreateWindowExA(DWORD exstyle, LPCSTR cls, LPCSTR title, DWORD style, int x, int y,
                     int w, int h, HWND parent, HMENU menu, HINSTANCE inst, void *param);
BOOL DestroyWindow(HWND hwnd);
BOOL ShowWindow(HWND hwnd, int cmd);
BOOL UpdateWindow(HWND hwnd);
BOOL SetWindowTextA(HWND hwnd, LPCSTR text);
int GetWindowTextA(HWND hwnd, LPSTR buf, int max);
int GetMessageA(MSG *msg, HWND hwnd, UINT min, UINT max);
int PeekMessageA(MSG *msg, HWND hwnd, UINT min, UINT max, UINT remove);
BOOL TranslateMessage(const MSG *msg);
LRESULT DispatchMessageA(const MSG *msg);
void PostQuitMessage(int code);
BOOL PostMessageA(HWND hwnd, UINT msg, WPARAM w, LPARAM l);
LRESULT SendMessageA(HWND hwnd, UINT msg, WPARAM w, LPARAM l);
LRESULT DefWindowProcA(HWND hwnd, UINT msg, WPARAM w, LPARAM l);
BOOL InvalidateRect(HWND hwnd, const RECT *r, BOOL erase);
HDC BeginPaint(HWND hwnd, PAINTSTRUCT *ps);
BOOL EndPaint(HWND hwnd, const PAINTSTRUCT *ps);
BOOL GetClientRect(HWND hwnd, RECT *r);
HDC GetDC(HWND hwnd);
int ReleaseDC(HWND hwnd, HDC dc);
UINT_PTR SetTimer(HWND hwnd, UINT_PTR id, UINT ms, void *proc);
BOOL KillTimer(HWND hwnd, UINT_PTR id);
HCURSOR LoadCursorA(HINSTANCE inst, LPCSTR name);
HICON LoadIconA(HINSTANCE inst, LPCSTR name);
int GetSystemMetrics(int index);
int DrawTextA(HDC dc, LPCSTR text, int len, RECT *r, UINT fmt);
HWND SetFocus(HWND hwnd);
HWND FindWindowA(LPCSTR cls, LPCSTR title);
BOOL UnregisterClassA(LPCSTR cls, HINSTANCE inst);
BOOL GetCursorPos(POINT *p);
BOOL SetCursorPos(int x, int y);
int ShowCursor(BOOL show);
HWND SetCapture(HWND hwnd);
BOOL ReleaseCapture(void);
BOOL ClipCursor(const RECT *r);
BOOL ClientToScreen(HWND hwnd, POINT *p);
int GetKeyState(int vk);
BOOL SetWindowPos(HWND hwnd, HWND after, int x, int y, int w, int h, UINT flags);
BOOL SetProcessDPIAware(void);

#define SWP_NOSIZE 0x0001
#define SWP_NOMOVE 0x0002
#define SWP_NOZORDER 0x0004

/* gdi32 */
BOOL TextOutA(HDC dc, int x, int y, LPCSTR text, int len);
DWORD SetTextColor(HDC dc, DWORD color);
DWORD SetBkColor(HDC dc, DWORD color);
int SetBkMode(HDC dc, int mode);
HGDIOBJ GetStockObject(int obj);
HBRUSH CreateSolidBrush(DWORD color);
HGDIOBJ SelectObject(HDC dc, HGDIOBJ obj);
BOOL DeleteObject(HGDIOBJ obj);
BOOL Rectangle(HDC dc, int l, int t, int r, int b);
BOOL Ellipse(HDC dc, int l, int t, int r, int b);
BOOL MoveToEx(HDC dc, int x, int y, POINT *old);
BOOL LineTo(HDC dc, int x, int y);
HBITMAP CreateDIBSection(HDC dc, const BITMAPINFO *info, UINT usage, void **bits, HANDLE section, DWORD offset);
HDC CreateCompatibleDC(HDC dc);
BOOL DeleteDC(HDC dc);
BOOL BitBlt(HDC dst, int x, int y, int w, int h, HDC src, int sx, int sy, DWORD rop);
int StretchDIBits(HDC dc, int dx, int dy, int dw, int dh, int sx, int sy, int sw, int sh,
                  const void *bits, const BITMAPINFO *info, UINT usage, DWORD rop);
int SetStretchBltMode(HDC dc, int mode);

#define RGB(r, g, b) ((DWORD)(((BYTE)(r)) | (((BYTE)(g)) << 8) | (((BYTE)(b)) << 16)))

#endif
