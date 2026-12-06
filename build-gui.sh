#!/usr/bin/env bash
# CrateDock GUI 构建脚本（Windows / GNU 工具链）
# 用法：在 Git Bash 中运行  bash build-gui.sh

set -e
ROOT="$(cd "$(dirname "$0")" && pwd)"
MINGW_BIN="${MINGW_BIN:-$ROOT/../mingw64/mingw64/bin}"

if [ ! -f "$MINGW_BIN/gcc.exe" ]; then
  echo "ERROR: 找不到 MinGW gcc.exe，请把 MINGW_BIN 指向 MinGW 的 bin 目录"
  echo "当前 MINGW_BIN=$MINGW_BIN"
  exit 1
fi

export PATH="$MINGW_BIN:/c/Users/Administrator/.cargo/bin:$PATH"
export RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu

cd "$ROOT/src-tauri"
echo "== 检查工具链 =="
rustc --version
gcc --version | head -1

echo "== 编译（debug）=="
cargo build

echo "== 产物 =="
ls -lh target/debug/cratedock.exe
echo "完成：target/debug/cratedock.exe"
