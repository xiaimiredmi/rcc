#!/bin/sh
# rcc 安装脚本（Linux / macOS）
#   sh install.sh              安装到 /usr/local（无权限时自动用 sudo）
#   PREFIX=~/.local sh install.sh   安装到指定前缀
#   sh install.sh --test       安装后跑一遍测试套件
set -e

PREFIX="${PREFIX:-/usr/local}"
RUN_TEST=0
for a in "$@"; do
    case "$a" in
        --test) RUN_TEST=1 ;;
        --help|-h)
            echo "用法: sh install.sh [--test]"
            echo "环境变量 PREFIX 指定安装前缀（默认 /usr/local）"
            exit 0
            ;;
    esac
done

cd "$(dirname "$0")"

# 1. 找到 cargo
if command -v cargo >/dev/null 2>&1; then
    CARGO=cargo
elif [ -x "$HOME/.cargo/bin/cargo" ]; then
    CARGO="$HOME/.cargo/bin/cargo"
else
    echo "错误: 没有找到 cargo。请先安装 Rust:"
    echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
    exit 1
fi

echo "==> 使用 $CARGO ($($CARGO --version))"

# 2. 优先用预编译二进制，没有才现编
SRC=""
if [ -x dist/linux/rcc ]; then
    SRC=dist/linux/rcc
    echo "==> 使用预编译二进制 dist/linux/rcc"
else
    echo "==> 编译 rcc (release)"
    "$CARGO" build --release
    SRC=target/release/rcc
fi

# 3. 选择安装方式
need_sudo=""
if [ ! -w "$PREFIX" ] && [ "$(id -u)" != "0" ]; then
    if command -v sudo >/dev/null 2>&1; then
        need_sudo="sudo"
    else
        echo "错误: $PREFIX 不可写且没有 sudo，请改用 PREFIX=~/.local sh install.sh"
        exit 1
    fi
fi

echo "==> 安装到 $PREFIX"
$need_sudo mkdir -p "$PREFIX/bin" "$PREFIX/lib/rcc/include"
$need_sudo install -m 755 "$SRC" "$PREFIX/bin/rcc"
for h in include/*.h; do
    $need_sudo install -m 644 "$h" "$PREFIX/lib/rcc/include/"
done

# 4. 验证
echo "==> 验证"
"$PREFIX/bin/rcc" --version

TMPC=$(mktemp /tmp/rcc-check-XXXXXX.c)
TMPB=$(mktemp /tmp/rcc-check-XXXXXX)
cat > "$TMPC" <<'EOF'
#include <stdio.h>
int main(void) { printf("rcc install ok\n"); return 0; }
EOF
"$PREFIX/bin/rcc" -o "$TMPB" "$TMPC"
OUT=$("$TMPB")
rm -f "$TMPC" "$TMPB"
if [ "$OUT" != "rcc install ok" ]; then
    echo "错误: 自检失败"
    exit 1
fi
echo "    $OUT"

# 5. 可选测试
if [ "$RUN_TEST" = "1" ]; then
    echo "==> 运行测试套件（与 gcc 对照）"
    python3 tests/run_tests.py
fi

echo ""
echo "安装完成：$PREFIX/bin/rcc"
echo "头文件目录：$PREFIX/lib/rcc/include"
echo ""
echo "试用："
echo "  echo 'int main(){return 0;}' > a.c && rcc a.c -o a && ./a"
echo "当作 CC 用："
echo "  export CC=rcc"