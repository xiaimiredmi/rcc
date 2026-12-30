#!/bin/sh
# Package the four Linux host binaries into Debian packages (no debhelper,
# only dpkg-deb).
#
#   ./packaging/build-deb.sh            # run from the repository root
#
# Output lands in dist/deb/:
#   rcc_0.1.0-1_amd64.deb   x86_64 static
#   rcc_0.1.0-1_arm64.deb   aarch64 static (phones/Termux/64-bit Raspberry Pi)
#   rcc_0.1.0-1_i386.deb    i686 static (legacy 32-bit PCs)
#   rcc_0.1.0-1_armhf.deb   armv7 static
#
# Installed layout:
#   /usr/lib/rcc/<ver>/rcc        real binary, versioned dir
#   /usr/lib/rcc/<ver>/include    headers next to it, found automatically
#   /usr/bin/rcc                  symlink to the real binary
#   /usr/share/doc/rcc/...
#   /usr/share/man/man1/rcc.1.gz
set -e

VER=1.4.20
REL=1
ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT="$ROOT/dist/deb"
STAGE="$ROOT/target/deb"

mkdir -p "$OUT"
rm -rf "$STAGE"
mkdir -p "$STAGE"

# arch name : source binary : deb architecture field
build_one() {
    debarch="$1"
    srcexe="$2"
    [ -f "$srcexe" ] || { echo "skip $debarch: $srcexe not found"; return 0; }

    d="$STAGE/rcc_${VER}-${REL}_${debarch}"
    rm -rf "$d"
    mkdir -p "$d/DEBIAN" "$d/usr/bin" "$d/usr/lib/rcc/${VER}" "$d/usr/share/doc/rcc" \
             "$d/usr/share/man/man1"

    cp "$srcexe" "$d/usr/lib/rcc/${VER}/rcc"
    chmod 0755 "$d/usr/lib/rcc/${VER}/rcc"
    cp -r "$ROOT/include" "$d/usr/lib/rcc/${VER}/include"
    ln -sf "/usr/lib/rcc/${VER}/rcc" "$d/usr/bin/rcc"
    cp "$ROOT/README.md" "$d/usr/share/doc/rcc/README.md"
    cp "$ROOT/packaging/HOWTO-linux.txt" "$d/usr/share/doc/rcc/HOWTO-linux.txt" 2>/dev/null || true
    cp "$ROOT/packaging/rcc.1" "$d/usr/share/man/man1/rcc.1"
    gzip -9n "$d/usr/share/man/man1/rcc.1"

    cat > "$d/usr/share/doc/rcc/copyright" <<'EOF'
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: rcc

Files: *
Copyright: rcc authors
License: MIT
 Permission is hereby granted, free of charge, to any person obtaining a copy
 of this software and associated documentation files (the "Software"), to deal
 in the Software without restriction, including without limitation the rights
 to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 copies of the Software, and to permit persons to whom the Software is
 furnished to do so, subject to the following conditions:
 .
 The above copyright notice and this permission notice shall be included in
 all copies or substantial portions of the Software.
 .
 THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND.
EOF

    size=$(du -sk "$d" | cut -f1)
    # The binary is fully static, so there is no libc dependency; keep hard
    # deps empty so it installs on any distro.
    cat > "$d/DEBIAN/control" <<EOF
Package: rcc
Version: ${VER}-${REL}
Section: devel
Priority: optional
Architecture: ${debarch}
Installed-Size: ${size}
Maintainer: rcc <rcc@localhost>
Description: tiny self-contained C compiler (no gcc/clang/ld needed)
 rcc compiles C source straight to a native executable using its own
 lexer, preprocessor, code generator, assembler and linker. It does not
 call out to as, ld or cc at runtime, so a single static binary is enough
 to build programs.
 .
 Targets: x86-64 (System V), i386, AArch64, armv7, Win64 PE32+, Win32 PE32.
 Headers are minimal (stdio/stdlib/string/math/...) and shipped next to
 the binary in /usr/lib/rcc/<version>/include.
EOF

    # After an upgrade, old version directories remain under /usr/lib/rcc/:
    # /usr/bin/rcc is a symlink to the new version, so the wrong binary is
    # never run, but old dirs waste space. The postinst keeps only the current
    # version, matching the Windows installer cleanup behavior.
    cat > "$d/DEBIAN/postinst" <<POSTINST
#!/bin/sh
set -e
KEEP="/usr/lib/rcc/${VER}"
for dir in /usr/lib/rcc/*; do
    if [ ! -d "\$dir" ]; then
        continue
    fi
    if [ "\$dir" = "\$KEEP" ]; then
        continue
    fi
    rm -rf "\$dir"
done
exit 0
POSTINST
    chmod 0755 "$d/DEBIAN/postinst"

    ( cd "$d" && find usr -type f -exec md5sum {} \; > DEBIAN/md5sums )
    chmod 0644 "$d/DEBIAN/md5sums"
    chown -R 0:0 "$d" 2>/dev/null || true

    rm -f "$OUT/rcc_${VER}-${REL}_${debarch}.deb"
    dpkg-deb --build --root-owner-group "$d" "$OUT/rcc_${VER}-${REL}_${debarch}.deb" >/dev/null
    echo "built $OUT/rcc_${VER}-${REL}_${debarch}.deb"
}

T="$ROOT/target"
build_one amd64 "$T/x86_64-unknown-linux-gnu/release/rcc"
build_one arm64 "$T/aarch64-unknown-linux-musl/release/rcc"
build_one i386  "$T/i686-unknown-linux-musl/release/rcc"
build_one armhf "$T/armv7-unknown-linux-musleabihf/release/rcc"

echo
ls -l "$OUT"
