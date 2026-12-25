#!/bin/sh
# Builds the Film engine (bindings/wasm) to WebAssembly into public/engine, where the
# editor loads it from its own package. Needs wasm-pack.
set -eu
web="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(cd "$web/.." && pwd)"
if toolchain="$(rustc --print sysroot 2>/dev/null)" && [ -d "$toolchain/lib" ]; then
  export DYLD_FALLBACK_LIBRARY_PATH="$toolchain/lib${DYLD_FALLBACK_LIBRARY_PATH:+:$DYLD_FALLBACK_LIBRARY_PATH}"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo/target}"
cd "$repo"
wasm-pack build bindings/wasm --target web --release --no-typescript --out-dir "$web/public/engine"
rm -f "$web/public/engine/.gitignore" "$web/public/engine/package.json"
# The fonts the engine draws text with, each a file it asks for when a project needs it (the names
# in crates/support/text/src/shipped.rs): the kit's own, and those of the kition-fonts checkout next
# to the repository, or KITION_FONTS_DIR, each with its licence. bindings/wasm/build.rs builds those
# into the executable.
shared="${KITION_FONTS_DIR:-$repo/../kition-fonts}/fonts"
rm -rf "$web/public/resources/fonts"
mkdir -p "$web/public/resources/fonts"
cp "$repo"/assets/fonts/*.ttf "$repo"/assets/fonts/OFL-*.txt "$web/public/resources/fonts/"
for entry in \
  droid-sans-fallback/DroidSansFallbackFull.ttf:NOTICE:DroidSansFallback-NOTICE.txt \
  nanum-gothic/NanumGothic-Regular.ttf:OFL.txt:NanumGothic-OFL.txt; do
  file="${entry%%:*}"
  licences="${entry#*:}"
  if [ ! -f "$shared/$file" ]; then
    echo "error: no $file in $shared: set KITION_FONTS_DIR to a kition-fonts checkout" >&2
    exit 1
  fi
  cp "$shared/$file" "$web/public/resources/fonts/"
  cp "$shared/${file%%/*}/${licences%%:*}" "$web/public/resources/fonts/${licences#*:}"
done
