#!/usr/bin/env bash
# Build the Windows (x64, MSVC) app on Linux: GitLab's free Windows machine stops a job after two
# hours, which is not enough for this build. Run from the workspace root on Ubuntu 24.04 with
# clang, lld, llvm and cargo-xwin installed.
#
# cargo-xwin downloads Microsoft's CRT and Windows SDK. Setting XWIN_ACCEPT_LICENSE=1 accepts their
# licence: https://go.microsoft.com/fwlink/?LinkId=2086102
#
# Result: target/x86_64-pc-windows-msvc/release/filmcraft.exe
set -euo pipefail

TARGET=x86_64-pc-windows-msvc
WORK="$PWD/target/windows-cross"
mkdir -p "$WORK"
VERSION="$(awk '/^\[/ { p = ($0 == "[workspace.package]") } p && $1 == "version" { gsub(/[" ]/, "", $3); print $3; exit }' Cargo.toml)"
COMMAS="$(echo "${VERSION%%-*}" | tr . ,),0"

# apps/filmcraft/build.rs embeds the icon and version only when it runs on Windows, so do the same here.
cp assets/app-icon/filmcraft.ico "$WORK/app.ico"
cat >"$WORK/app.rc" <<RC
1 ICON "app.ico"
1 VERSIONINFO
FILEVERSION $COMMAS
PRODUCTVERSION $COMMAS
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "ProductName", "Bang On Pro"
      VALUE "FileDescription", "Bang On Pro video editor"
      VALUE "FileVersion", "$VERSION"
      VALUE "ProductVersion", "$VERSION"
      VALUE "LegalCopyright", "Copyright (c) the FilmCraft contributors. MIT OR Apache-2.0."
      VALUE "OriginalFilename", "filmcraft.exe"
      VALUE "InternalName", "filmcraft"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
RC
(cd "$WORK" && llvm-rc /no-preprocess /FO app.res app.rc)

export RUSTFLAGS="-C target-feature=+crt-static"

# Fail in the first minutes, not the last, when the compiler, the SDK or the resource don't work.
if [[ ! -f "$WORK/check/ok" ]]; then
  rm -rf "$WORK/check"
  cargo new --quiet --vcs none --name linkcheck "$WORK/check"
  echo '[workspace]' >>"$WORK/check/Cargo.toml"
  (cd "$WORK/check" && CARGO_TARGET_DIR="$WORK/check/target" cargo xwin rustc --release --target "$TARGET" -- -C link-arg="$WORK/app.res")
  llvm-readobj --coff-resources "$WORK/check/target/$TARGET/release/linkcheck.exe" | grep VERSIONINFO >/dev/null
  touch "$WORK/check/ok"
fi
echo "early check passed: compiler, Windows SDK, icon and version all work"

cargo xwin rustc --release --locked -p filmcraft --bin filmcraft --features filmcraft/neural-voices --target "$TARGET" -- -C link-arg="$WORK/app.res"
llvm-readobj --coff-imports "target/$TARGET/release/filmcraft.exe" | grep -E '^ *Name: .*\.(dll|DLL|drv)' | sort -u
