#!/bin/bash
# Build the pinned upstream libopus for the host tests and iPhone arm64.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:?output directory required}"
mkdir -p "$OUT/src"
echo "9480e329e989f70d69886ded470c7f8cfe6c0667cc4196d4837ac9e668fb7404  $ROOT/vendor/opus-1.5.2.tar.gz" | shasum -a 256 -c -
tar -xzf "$ROOT/vendor/opus-1.5.2.tar.gz" -C "$OUT/src" --strip-components=1
common=(-DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DOPUS_BUILD_TESTING=OFF -DOPUS_BUILD_PROGRAMS=OFF -DOPUS_INSTALL_PKG_CONFIG_MODULE=OFF -DCMAKE_POSITION_INDEPENDENT_CODE=ON)
cmake -S "$OUT/src" -B "$OUT/host" "${common[@]}"
cmake --build "$OUT/host" --config Release --parallel 4
cmake -S "$OUT/src" -B "$OUT/ios" "${common[@]}" \
    -DCMAKE_SYSTEM_NAME=iOS -DCMAKE_OSX_SYSROOT=iphoneos -DCMAKE_TRY_COMPILE_TARGET_TYPE=STATIC_LIBRARY \
    -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=15.0
cmake --build "$OUT/ios" --config Release --parallel 4
lipo -info "$OUT/ios/libopus.a"
cp "$OUT/src/COPYING" "$OUT/OPUS-LICENSE.txt"
