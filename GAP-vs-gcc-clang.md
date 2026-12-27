# rcc 1.4.7 与 GCC / Clang 的差距清单

口径说明：**[实测]** = 本机命令实际验证；**[审计]** = 源码检索确认；**[文档]** = README/SPEC 自述。
所有实测均使用 `target/release/rcc` 1.4.7（build 2026-12-13）。

## 0. 一句话结论

单文件、自包含、教学级 C 程序可用；距离"能替系统编译器"还差六道断层：
**预定义宏 → libc 覆盖面 → ABI 互操作 → 链接（.a/.so）→ 内联汇编 → 优化与调试信息**。

---

## 1. 预处理器（影响面最大，成本最低）

| 缺口 | 状态 |
|---|---|
| `__STDC__` / `__STDC_VERSION__` / `__STDC_HOSTED__` | 1.4.8 已按 `--std` 注入：`--std=c23` → 202311L；`-ffreestanding` → HOSTED=0 [实测] |
| `__linux__` / `__unix__` / `__x86_64__` / `__i386__` / `__aarch64__` / `__arm__` / `_WIN32` / `_WIN64` / `__LP64__` / `__SIZEOF_POINTER__` / `__BYTE_ORDER__` / `__CHAR_BIT__` | 1.4.8 已按 ABI 注入；`__GNUC__` 不伪造，改 `__rcc__`=1 / `__rcc_version__`=10407 [实测] |
| `__FILE__` / `__LINE__` / `__DATE__` / `__TIME__` / `__COUNTER__` / `__func__` / `__BASE_FILE__` | 1.4.8 已实现（`__func__` 为函数内预定义标识符）；`__TIME__` 报 UTC、gcc 报本地时间 [实测] |
| `_Pragma("...")` | 不支持，E0204 [实测] |
| `#include_next` | 不支持，unknown directive [实测] |
| `#pragma once` | 1.4.8 已实现（include-once 去重）[实测] |
| `#pragma pack(N)` | 1.4.8 起显式 E0400 阻断（不再静默忽略）[实测] |
| `#pragma message` | 1.4.8 起输出警告（不再静默）[实测] |
| `#line` | 1.4.8 已生效：改行号与逻辑文件名，`__LINE__`/`__FILE__` 跟随 [实测] |
| `__has_include` / `__has_builtin` / `__has_attribute` / `__has_feature` | `__has_include`/`__has_builtin`/`__has_attribute`/`__has_c_attribute` 已支持；`__has_feature` 未实现 [实测] |
| `__VA_OPT__` | 1.4.8 已支持（空参消隐 + 内容替换）[实测] |
| `#elifdef` / `#elifndef` | 1.4.8 已支持 [实测] |
| `#if` 里出现函数式宏（如内核 `IS_ENABLED(x)`） | 不支持，选集 nlattr.c 因此失败 [实测] |
| `-M` / `-MM` / `-MD` / `-MMD` 依赖生成 | 1.4.8 已实现（`-M`/`-MM` 打 make 规则，`-MD`/`-MMD` 写 `.d` 并继续编译；`-MM` 排除系统头）[实测] |

后果：任何用 `#ifdef __x86_64__` / `#if __STDC_VERSION__ >= ...` 做分支的真实项目，
一律走错分支。这是"编译不过/编出来行为不对"的头号原因。

## 2. 语言特性

**C11**
- `_Generic`：1.4.8 已实现（类型选择 + default；控制表达式不求值，数组/函数退化）[实测]
- `_Atomic`：只当限定符吃掉，无原子语义；`<stdatomic.h>` 1.4.8 已提供**单线程语义**版本（atomic_* 类型 + 全套操作宏，memory_order 忽略）[审计+实测]
- `_Thread_local` / `__thread`：1.4.8 单线程语义实现（映射为静态全局/块级静态，因 rcc 无 pthreads，TLS==static）；完整 ELF TLS 重定位待做 [实测]
- `_Complex` / `<complex.h>`：无 [审计]
- `_Static_assert`：支持
- `_Alignof`：支持；`_Alignas`：不支持（E0204）[实测]

**C17**：核心语法基本齐（VLA、复合字面量、指定初始化器、匿名成员、柔性数组、`_Noreturn`）

**C23**
- `bool` / `true` / `false` 关键字：1.4.8 已实现（`--std=c23` 下无需 stdbool.h）；`nullptr`：已实现（`sizeof(nullptr)==8`，`nullptr_t` 类型名与 `<stddef.h>` typedef 已补）[实测]
- `constexpr`：1.4.8 对象（块作用域 + 文件作用域标量 + 常量初值 + 数组长度/case 使用）已实现；C23 无 `constexpr` 函数，按 gcc 语义显式诊断拒绝 [实测]
- `auto` 类型推导：1.4.8 已实现 `auto name = expr`（含数组/函数退化）；`*`/`[]`/多声明符显式阻断 [实测]
- `typeof_unqual`：按 `typeof` 别名解析；rcc 不建模 qualifier，故天然去限定（`const` 全局不追踪的差异另记）[实测]
- `#embed`：无
- `[[attribute]]` 标准属性语法：1.4.8 语法接受（声明前/尾随/语句位置）；`[[deprecated]]` 使用点警告；`[[noreturn]]` 调用作为终止语句抑制返回警告；`[[maybe_unused]]` 抑制 `-Wall` 未使用变量警告 [实测]
- `_BitInt(N)`，N ≤ 64：已实现（x86-64），存储按 N 向上取整到 1/2/4/8 字节，每次运算按 N 位回绕；局部变量、全局变量、结构体/联合成员、数组、函数参数与返回值全覆盖，`tests/c23/bitint_t3.c` 与 clang 18 `-std=c23` 逐行一致 [实测]
- `_BitInt(N)`，N > 64：显式 E0400 阻断（`N > 64 is not implemented in this build`）。后端只有一个 64 位 limb，按 64 位算会静默回绕，所以选择拒绝而不是算错 [实测]
- `static_assert` 关键字形式：已支持（`_Static_assert` 与 `static_assert` 均可）
- `0b1010` 二进制字面量、`1'000` 数字分隔符：1.4.8 已支持（词法层，含浮点分隔符）[实测]
- `<stdbit.h>`：已实现

**GNU 扩展**
- K&R 老式函数定义：1.4.8 起显式 E0204 诊断阻断（`expected a type specifier`）[实测]
- `__builtin_alloca` / `__builtin_trap`：未定义 [实测]；`__builtin_unreachable`：已实现（`unreachable()` 宏，到达即 trap）
- `__attribute__((section("...")))`：解析后忽略，不产生目标 section [实测：无 .foo 段]
- constructor / destructor / weak / alias / visibility / format / noreturn 等属性：解析后无作用
- 已支持：aligned、packed（真实作用于布局）、语句表达式、`typeof`、case 范围、`##` 粘贴、`__builtin_expect/constant_p/choose_expr/types_compatible_p/offsetof/memcpy/memset/memcmp`、`__attribute__` 全位置解析

**类型模型限制**
- `long double` = `double`，`sizeof(long double) == 8`（x86-64 GCC 是 16）[实测]；1.4.8 起解析期发出非静默警告
- `_Float128` / `__float128`：无
- 位域宽于基类型被拒绝，而非截断 [文档]
- `__int128`：仅 x64 完整；Win64 128 除法未映射；i386/a64/armv7/win32 仅识别类型、不生成代码 [文档+审计]

## 3. ABI 互操作（最致命）

- **结构体按值传参/返回用私有约定**：调用方传副本指针、被调方拷入自己栈帧。
  自家代码自洽，但**把结构体传给系统库函数就会错**（SysV/AAPCS/Win64 都不是这个规则）[文档]
- **va_list 不是真 ABI**：只有"栈上 char*"模型，没有 SysV 寄存器保存区、没有 Win64 shadow space。
  自己写的可变参函数被外部代码调用会读错；`printf` 是自家实现不是 glibc [文档+审计]
- **setjmp/longjmp 不可用**：x64 桩恢复帧 SIGSEGV；非 SysV 后端根本不发符号 [文档]
- long double ABI 不兼容
- 位域 ABi 细节未全面对齐 GCC
- 无 TLS 重定位、无 weak/alias 语义（1.4.8 起链接器全局符号采用「后定义胜」，用户对象可正确覆盖 libc 符号）
- 混合链接的现实后果：rcc 生成的 `.o` 能被 gcc 链接（好），但反过来不行（见 §4）

## 4. 链接与目标文件

- **静态库 `.a` 不支持**：`rcc m.c libl.a` → `undefined symbol` [实测]
- **动态链接完全不支持**：无 `.so` 产物；`-shared` / `-fPIC` 被静默接受但无效果 [实测]
- **外部 `.o` 不能由 rcc 链接器消费**：gcc 编译的 `.o` 喂给 rcc → `undefined symbol` [实测]
- 反向可行：rcc 的 `.o` 是 GNU 兼容 ELF 可重定位文件，gcc 可正常链接 [实测]
- 无 PIE、无 LTO、无 `--gc-sections`、无符号版本/版本脚本、无 `.init_array` 完整语义
- 产物特征：静态链接、无 PT_INTERP、连 section header 都不写 [实测]
- `.s` 可汇编（自家汇编器），`-T` 链接脚本雏形（裸机）

## 5. 库（libc / libm）

**完全没有**
- ~~`<math.h>` / libm~~ ✅ 1.4.8 已新建：`sqrt`/`fabs`（SSE 内建）+ `floor`/`ceil`/`trunc`/`round`/`fmod`/`exp`/`log`/`sin`/`cos`/`tan`/`asin`/`acos`/`atan`/`atan2`/`sinh`/`cosh`/`tanh`/`pow`（自包含级数，精度/范围见矩阵）；`ldexp`/`frexp`/`hypot` 等仍缺

**缺函数（相对 glibc）**
- stdio：`tmpfile`（`fprintf`/`fseek`/`ftell`/`rewind`/`setvbuf` 1.4.8 已补；`fprintf` 仅 x64 有变参 shim，其它后端返回 -1）
- string：`strtok`/`strerror` 1.4.8 已补（`strdup`/`strndup`/`memccpy`/`strchr`/`strrchr`/`strstr`/`memchr`/`strncat` 亦已补）
- stdlib：`system` 返回 -1（无 fork/exec，显式）（`aligned_alloc`/`free_sized`/`free_aligned_sized`/`strtoul`/`strtoll`/`strtoull`/`strtod`/`atof`/`qsort`/`bsearch`/`atexit`/`getenv` 1.4.8 已补；`aligned_alloc` 仅 align<=8，`getenv` 仅 x64）
- 时间：`sleep`、`usleep`（`time`/`clock`/`timespec_get` 1.4.8 已补，x64 真 syscall，其它后端返回错误值）
- POSIX：`open`/`read`/`write`/`close`/`stat`/`mmap` 等（内部有 `__sys_*`，未导出为公开 API）
- 网络 / 线程 / 信号 / locale / 宽字符：全无

**已有**：printf/sprintf/snprintf/puts/putchar/getchar/scanf/sscanf/fscanf/fopen/fclose/fgetc/fputc/fgets/fputs/fread/fwrite/feof/fflush/remove/rename/perror、malloc/calloc/realloc/free/exit/abort/atoi/atol/strtol/abs/rand/srand、strlen/strcpy/strncpy/strcat/strcmp/strncmp/memcpy/memmove/memset/memcmp、assert/ctype/stdint/stddef/stdbool/stdbit/stdarg

**printf 已实测的缺陷**
- ~~`%.10f` → 只输出 9 位小数~~ ✅ 1.4.8 已修（≤17 位）
- ~~`%.15f` → 同样卡在 9 位~~ ✅ 1.4.8 已修
- ~~`%e` → 不实现，退回 `%f`~~ ✅ 1.4.8 已实现（`3.333333e-01` 与 glibc 一致）
- ~~`%+d` → 丢加号~~ ✅ 1.4.8 已修
- ~~`%#x` → 丢 `0x` 前缀~~ ✅ 1.4.8 已修（`%#o` 同步修）
- `%.Nf` 在 .5 边界最后一位可能与 glibc 不同（文档自述）

**scanf 已实测的缺陷**
- ~~只支持 `%d` / `%s` / `%c`~~ ✅ 1.4.8 已补 `%u/%x/%o/%i/%f/%lf/%e/%g`（含宽度/`*`/长度修饰跳过、`%i` 进制自动探测、浮点含小数/指数）
- `%p`、`%[` 扫描集、`%n` 仍缺（显式诊断）

**已修好（1.4.7）**：calloc 乘法溢出保护、realloc 走空闲表回收

## 6. 内联汇编

- **仅 x64**；i386/aarch64/armv7/win32 一律 `asm not supported on this target` 阻断
- 白名单约 21 个助记符族：`bsf bsr bt bts btr btc or and xor lock sbb cmovz cmovnz cmove cmovne setc setnc setb setae sete setne` [审计]
- 只支持**单行**模板；多行、`call`、`jmp`、`jnz`/`jz` 一律判定不支持 [审计]
- `asm goto`：不绑定标号（bitmap.c 因此 E0400 失败）[实测]
- ALTERNATIVE 补丁块无模型：memweight.c 走"软件回退空操作"，能过编译但**不是功能完整的补丁语义**
- 无数字本地标号 `1f/1b`、无 early-clobber（`=&r`）、无跨后端 asm 直通
- clobber 只覆盖常用 call-saved 寄存器集，显式拒绝 clobber rbp

## 7. 优化与调试

- 优化只有 `-O0/-O1/-O2` 的窥孔级；**无寄存器分配、无循环优化、无内联（除 static inline 可达性裁剪）、无向量化**
- `-O3` / `-Os` / `-Oz` / `-Ofast` / `-flto`：静默接受、无任何效果 [实测]
- **DWARF 部分**：`-g` 在 x86-64 ELF 上产出 `.debug_line`（函数级行表），`readelf --debug-dump=decodedline` 可解码、gdb 可按函数断点；但**无 `.debug_info`/变量/类型**，i386/aarch64/armv7/PE 后端不产调试段 [实测]
  → 源码级逐语句单步、`print 变量`、`info locals` 仍不可用
- 无 ASan/UBSan/TSan、无覆盖率、无 PGO
- `-W` 开关：1.4.8 已支持 `-Wall`（未使用变量、返回缺失、格式串参数个数、隐式截断）、`-Werror`、`-Wno-*`、`-W<name>` [实测]- 无预编译头、无 `-save-temps` 完整流程

## 8. 后端与平台

- 有：linux x86-64、linux i386(musl)、linux aarch64(musl)、linux armv7(musleabihf)、win64 PE32+、win32 PE32
- 无：macOS（设计排除）、C++/ObjC（设计排除）、RISC-V / PowerPC / MIPS / s390x / wasm / SPARC、大端目标
- win32 PE32 **从未真实执行**（沙箱无 wine32），只验证了编译链接 [文档]
- 裸机仅 `-T` 脚本雏形

## 9. 真实代码验证（Linux 3.10.0 选集 40 文件）

- **21 通过 / 0 swallowed / 19 失败，52.5%**（final13）
- 19 个失败归类：
  - 18 个 `cannot dereference a non-pointer value`（嵌套 list_head 成员解析，deref 簇）
  - 1 个 bitmap.c：`asm goto label outputs are not bound`
  - 1 个 nlattr.c：`#if: IS_ENABLED(...)` 函数式宏
  - 2 个 E0204（percpu_counter.c / random32.c 的 shim 行）
- 双老内核 3.16.56 / 3.2.78 各 13/13 冒烟组通过
- **仍不能编译整个内核**；部分文件通过 ≠ 内核可编译

## 10. 已经对标 GCC 的部分（免得低估）

- 六后端整数/浮点基础代码生成，六目标零 FAIL（x64 55、i386 45、a64 49、armv7 45、win64 49、win32 编译链接）
- 结构体按值传参与返回（自家约定，功能正确）
- 指定初始化器、语句表达式、`typeof`、case 范围、`##`、`_Static_assert`、`__attribute__((aligned/packed))`
- x64 `__int128` 全套（含除模、双槽返回、全局初始化），t50 23/23 与 gcc 逐行一致
- 诊断质量：错误码 + 行列 + caret + help + ANSI 颜色 + `--fix` / `--fix-json`
- 金标准 `a.c` → PNG，49,348 B，md5 `3c82f8660d32ea15986552e7e81427aa`，五目标一致

## 11. 接手优先级建议

1. ~~预定义宏 + `__FILE__`/`__LINE__`~~ ✅ 1.4.8 已落地；~~`#line` 生效、`__has_include`/`__has_*`~~ ✅ 1.4.8 已落地（`__has_feature` 除外）
2. printf 精度 / `%e` / `%+` / `%#` 修正；scanf 补 `%f/%x/%u`
3. `<math.h>` + libm
4. `.a` 静态库与外部 `.o` 链接
5. 结构体 ABI、va_list ABI 对齐平台
6. 内联汇编：jcc/多行/asm goto/ALTERNATIVE
7. 选集 deref 簇 18 文件
8. `_Generic`、`_Thread_local`、C23 `bool`/`nullptr`/`_Alignas`
9. DWARF 调试信息
10. setjmp/longjmp
