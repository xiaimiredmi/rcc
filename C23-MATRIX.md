# C23-MATRIX — rcc 对标 ISO C23 特性矩阵

滚动更新。状态口径：

- ✅ 已实现 + 有回归用例 + 与 `gcc -std=c23`（或 `-std=c2x`）对拍一致
- 🟡 部分实现 / 有已知差异（注明差异）
- 🔴 不支持，但有显式英文诊断阻断
- ❌ 不支持且静默忽略（视为缺陷，待修）

对拍参照：Ubuntu 26.04 `gcc 15.2.0 -std=c23`；回归宿主：Ubuntu 24.04 `gcc 13.3.0`（55+3 全绿）。

---

## P0 · 语法与预处理器

| 特性 | 现状 | 状态 | 用例 | 对拍 |
|---|---|---|---|---|
| `bool` / `true` / `false` 关键字（无需 stdbool.h） | 已实现（`--std=c23` 下） | ✅ | `tests/t57_c23_bool.c` | `1 0 1` 一致 |
| `nullptr`（类型 `nullptr_t`） | 已实现：`nullptr` 零常量 + `nullptr_t` 类型名（`<stddef.h>`） | ✅ | `tests/t58_c23_nullptr.c`、`t66_c23_nullptr_t.c` | `1 8` / `1 8` 一致 |
| `constexpr`（对象与函数） | ✅ 对象（块作用域 + 文件作用域）；函数：C23 无 constexpr 函数，按 gcc 语义显式诊断 `constexpr requires an initialized data declaration` | `t73`、`t92`、`tests/c23/neg_constexpr_fn.c` | `ten/five/5 10`、`ten/5 10` 一致 |
| `typeof` / `typeof_unqual` 完整语义（去限定） | `typeof` 有；`typeof_unqual` 别名解析；qualifier 不建模故天然去限定 | 🟡 | `t47_compound_typeof`、`t71_c23_typeof_unqual` | 对拍通过；`const` 全局不追踪（差异在 `typeof(const)` 赋值，非 unqual） |
| `auto` 类型推导（C23 新语义） | 已实现（`auto name = expr` 推导+退化） | ✅ | `tests/t72_c23_auto.c` | `6 42 104` 一致；`*`/`[]`/多声明符显式阻断 |
| `_BitInt(N)` / `unsigned _BitInt(N)`（N ≤ 64） | 已实现（x86-64）：1/2/4/8 字节存储按 N 向上取整、每次运算按 N 位回绕、局部/全局/结构体/联合/数组/参数/返回值全覆盖 | 🟢 | `tests/c23/bitint_t3.c` | 17 行输出与 clang 18 `-std=c23` 逐行一致 |
| `_BitInt(N)`，N > 64 | 显式诊断阻断（E0400：`N > 64 is not implemented`） | 🔴 | 手写负数用例 | 只支持单 64 位 limb；拒绝而不是按 64 位静默回绕 |
| `[[attribute]]` 标准属性语法 | 语法接受；`[[deprecated]]` 使用点警告；`[[noreturn]]` 调用作为终止语句抑制返回警告；`[[maybe_unused]]` 抑制 `-Wall` 未使用变量警告；`[[nodiscard]]` 丢弃返回值警告 | ✅ | `t74_c23_deprecated.c`、`t75_c23_attr_syntax.c`、`t98_c23_attrs.c`、`t100_c23_nodiscard.c` | 对拍通过（stderr 差异不计） |
| `static_assert` 关键字形式 | 已支持（`_Static_assert` 与 `static_assert` 均可） | ✅ | `t99_c23_static_assert.c` | `ok` 一致 |
| 二进制字面量 `0b1010`、数字分隔符 `1'000'000` | 已实现（词法层） | ✅ | `tests/t60_c23_binary_literals.c`、`t61_c23_digit_sep.c` | `10 3 15` / `1000000 65535 128` 一致 |
| `u8` 字符字面量类型改为 `unsigned char` | 已实现（词法+类型） | ✅ | `tests/t67_c23_u8_char.c` | `97 1 4` 一致（`sizeof(u8'a')==1`） |
| `__VA_OPT__`（可变参数宏） | 已实现（空参消隐 + 内容替换） | ✅ | `tests/t68_c23_va_opt.c` | `42 / 1 2 / done / 5 11` 一致 |
| `#elifdef` / `#elifndef` | 已实现 | ✅ | `tests/t62_c23_elifdef.c` | `1 4` 一致 |
| `#warning` | 有（输出警告不中断） | ✅ | `tests/t70_c23_warning.c` | 对拍通过（stdout 一致） |
| 标签后跟声明（C23 放宽） | 已核对，可用 | ✅ | `tests/t63_c23_relaxations.c` | `0 0 3 3 7` 一致 |
| 空初始化器 `{}` | 已核对，可用 | ✅ | `tests/t63_c23_relaxations.c` | 同上 |
| 无名参数 `int f(int, int)` | 已核对，可用 | ✅ | `tests/t63_c23_relaxations.c` | 同上 |
| `()` 规范为 `(void)`（不接受多余实参） | 已实现：`--std=c23` 下 `()`/`(void)` 多余实参显式报错 | ✅ | `t69_c23_void_sig.c` + `tests/c23/neg_*_extra.c` | 与 gcc 一致拒绝 |
| K&R 函数定义（C23 已移除，GCC 仍接受） | 显式诊断阻断 | 🔴 | `tests/c23/neg_knr.c` | E0204 `expected a type specifier` |

## P0 · 预定义宏

| 宏 | 状态 | 说明 |
|---|---|---|
| `__STDC__` = 1 | ✅ | 已注入 |
| `__STDC_VERSION__` = 201710L / 202311L | ✅ | 随 `--std` 变化；`--std=c23` 输出 202311L，与 gcc 15 一致（对拍见 `tests/c23/t01_version.c`） |
| `__STDC_HOSTED__` = 1 / `-ffreestanding` 时 0 | ✅ | 已注入 |
| `__STDC_IEC_559__` 等 | ✅（不定义） | 不谎报 |
| `__linux__` `__unix__` `__x86_64__` `__i386__` `__aarch64__` `__arm__` `_WIN32` `_WIN64` `__LP64__` `__SIZEOF_POINTER__` `__BYTE_ORDER__` `__CHAR_BIT__` | ✅ | 按 ABI 注入 |
| `__GNUC__` 等 | ✅（不伪造） | 自定义 `__rcc__`=1、`__rcc_version__`=10407 |
| `__FILE__` `__LINE__` `__DATE__` `__TIME__` `__COUNTER__` `__BASE_FILE__` | ✅ | 动态展开；`__TIME__` 报告 UTC（gcc 报告本地时间），格式一致 |
| `__func__` | ✅ | 函数体内返回函数名字符串 |
| `#line` 真正改行号/文件名 | ✅ | `tests/t65_c23_line.c`；`#line 500 "virt.c"` 后 `__LINE__`/`__FILE__` 与 gcc 一致 |
| `__has_include` / `__has_attribute` / `__has_builtin` / `__has_c_attribute` | ✅ | `tests/t64_c23_has_feature.c`；`__has_attribute` 仅对 aligned/packed 返回 1，`__has_c_attribute` 恒 0（`[[attr]]` 仅语法级，尚无标准属性语义） |

## P1 · C23 库

| 头/函数 | 状态 | 说明 |
|---|---|---|
| `<stdbit.h>` | ✅ | `stdc_leading/trailing_zeros`、`leading/trailing_ones`、`count_ones/zeros`、`first_leading/trailing_zero/one`、`bit_width/floor/ceil`、`has_single_bit`（`unsigned` 版 + `_ul`/`_ull` 变体）；位号 1-based | `t95_c23_stdbit.c` |
| `<stdckdint.h>` | 🟡 | `ckd_add/ckd_sub/ckd_mul` 已实现（`__builtin_choose_expr` + `__builtin_types_compatible_p` 泛型，支持 int/unsigned int/long/unsigned long；其它类型落入未定义符号 → 链接期显式失败） |
| `<stdatomic.h>` | 🟡 | 已新增：atomic_* 类型 + load/store/exchange/fetch_*/compare_exchange/flag/fence（**单线程语义**，memory_order 接受并忽略，文档说明）；`_Atomic` 类型限定符未实现 |
| `<string.h>` `strdup/strndup/memccpy` | ✅ | `t76_c23_string.c`、`t88_c23_str_stdlib.c`、`t89_c23_qsort_strtok.c`（strchr/strrchr/strstr/memchr/strncat/strtok/strerror 亦补） |
| `<stdlib.h>` `free_sized/free_aligned_sized/aligned_alloc` | 🟡 | `t77/t88/t89/t90/t91`；`aligned_alloc` 仅 `align<=8`；`strtoul/strtoll/strtoull/strtod/atof/qsort/bsearch/atexit/getenv` 已补；`getenv` 仅 x64（其它后端返回 NULL，如实）；`system` 返回 -1（无 fork/exec，显式） |
| `<math.h>` | 🟡 | 已新建：`sqrt/fabs`（SSE 内建）+ `floor/ceil/trunc/round/fmod/pow/exp/log/sin/cos/tan/asin/acos/atan/atan2/sinh/cosh/tanh`（自包含级数实现，精度 ~1e-12、|x|<2^63 范围） |
| `<stdio.h>` `fprintf/fseek/ftell/rewind/setvbuf` | 🟡 | `fprintf`（x64 shim）/`fseek`/`ftell`/`rewind`/`setvbuf` 已补（`t79`）；printf `%.Nf`（≤17）、`%e`、`%+d`、`%#x/%#o`、`%g/%G`（`t96`）已修；`%n`/`%a`/`*` 宽度精度仍缺 |
| `<time.h>` | 🟡 | `time`/`clock`/`timespec_get`（x64 真 syscall；其它后端返回 -1/0 并文档标注） |
| `<stddef.h>` `nullptr_t`、`unreachable` 宏 | ✅ | `nullptr_t` 已入 `<stddef.h>`（C23 门控）；`unreachable()` → `__builtin_unreachable()`（`t98`），到达即 trap |

## P1 · 类型与语义

| 特性 | 状态 | 说明 |
|---|---|---|
| `long double` x86-64 80 位 x87（`sizeof==16`） | ❌ | 当前 = double（8 字节），**非静默**：解析期警告 `long double is treated as double` |
| `_Float128` / `_Decimal32/64/128` / `_Float16/32/64` | 🔴 | 显式 E0400 诊断（`unsupported type: '_Float128' is not implemented`），`tests/c23/neg_float128.c` |
| 位域布局与 GCC 对齐 | 🟡 | 部分对齐，超宽位域行为待核对 |
| `_Generic` | ✅ | `tests/t84_c23_generic.c`（类型选择 + default，含数组→指针退化） |
| `_Thread_local` / `__thread` | 🟡 单线程语义：映射为静态全局/块级静态（rcc 无 pthreads，TLS==static）；完整 ELF `.tdata/.tbss` 重定位待做 | `tests/t87_c23_tls.c` | `10 20 6 7 8` 一致 |

## P2 · 诊断与工具链

| 特性 | 状态 | 说明 |
|---|---|---|
| `-W` 警告族（至少 `-Wall`） | 🟡 | `-Wall` 已覆盖未使用变量、返回缺失、格式串参数个数、**隐式截断**（整数变窄且无显式强转）；实参传参截断仍待做（隐式声明已为 error） |
| `-Werror` / `-Wno-*` | ✅ | `-Werror` 使警告变错误；`-Wno-<name>` 抑制特定警告；`-W<name>` 单独启用 |
| `-std=c23` 真正切换语义 | ✅ | 关键字 + `__STDC_VERSION__` 已切换；其余语义随特性推进 |
| `-M/-MM/-MD/-MMD` 依赖生成 | ✅ | `-M`/`-MM` 打印 make 规则；`-MD`/`-MMD` 写 `.d` 并继续编译；`-MM` 排除系统头 |
| `-g` DWARF 行表 | 🟡 | x86-64 ELF 已产出 `.debug_line`（函数级行表，`t97`；`readelf --debug-dump=decodedline` 可解码）；i386/aarch64/armv7/PE 后端暂不产出调试段 |

---

## 已修复/新增（本轮 1.4.7 → 1.4.8）

1. `--std=` 解析（c99/c11/c17/c23 + gnu 前缀），非法值显式诊断。
2. 预定义宏按 ABI + `--std` 注入；`__rcc__`/`__rcc_version__` 自定义，不伪造 `__GNUC__`。
3. 动态宏 `__FILE__`/`__LINE__`/`__DATE__`/`__TIME__`/`__COUNTER__`/`__BASE_FILE__`；`__func__`。
4. C23 关键字 `bool`/`true`/`false`/`nullptr`（`--std=c23` 启用）。
5. 新增回归：`tests/t57_c23_bool.c`、`t58_c23_nullptr.c`、`t59_c23_predef.c`；
   `tests/c23/` 对拍种子（t01_version、t02_dynamic_macros）。
6. 二进制字面量 + 数字分隔符（`t60`/`t61`）；`#elifdef`/`#elifndef`（`t62`）。
7. `#line` 生效 + `__has_include`/`__has_attribute`/`__has_builtin`/`__has_c_attribute`（`t64`/`t65`）。
8. `nullptr_t` 类型名（含 `<stddef.h>` typedef）+ `u8'c'` 字面量类型（`t66`/`t67`）。
9. `__VA_OPT__`（`t68`）。
10. `()`/`(void)` 多余实参拒绝 + `#warning`/`typeof_unqual` 对拍（`t69`/`t70`/`t71`）。
11. `auto` 类型推导（`t72`）；`_BitInt(N)` N ≤ 64 全链路（`tests/c23/bitint_t3.c`），N > 64 显式 E0400 阻断。
12. `constexpr` 对象（块作用域标量，`t73`）。
13. `[[attribute]]` 标准属性语法 + `[[deprecated]]` 使用点警告（`t74`/`t75`）。
14. `<string.h>` `strdup/strndup/memccpy` + `<stdlib.h>` `aligned_alloc/free_sized/free_aligned_sized`（`t76`/`t77`）。
15. `<time.h>` `time`/`clock`/`timespec_get`（`t78`）。
16. `<stdio.h>` `fprintf/fseek/ftell/rewind/setvbuf`（`t79`）。
17. printf `%.Nf` 精度修复（≤17 位，`t80`）。
18. printf `%e`/`%+d`/`%#x`/`%#o` 修复（`t81`）。
19. 新建 `<math.h>`：floor/ceil/trunc/round/fmod/exp/log/sin/cos/tan/pow（`t82`）。
20. 新建 `<stdckdint.h>`：`ckd_add/sub/mul` 溢出检查（`t83`）。
21. `_Generic` 类型选择表达式（`t84`）。
22. 修复 `一键-自检.bat` 的 `for /r` 枚举 bug（原脚本会误取 `include\rcc.exe`）。

## 已知差异（有据）

- `__TIME__`：rcc 报告 UTC，gcc 报告本地时区；格式一致。`__DATE__` 与 gcc 一致。
- 无（`nullptr_t` 已实现；`unreachable` 宏待做）。
