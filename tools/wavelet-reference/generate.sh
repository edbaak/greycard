#!/bin/sh
# Generate fixtures in an existing output directory, using a scratch directory.
set -eu
scratch=${1:?usage: generate.sh SCRATCH_DIR OUTPUT_DIR}
out=${2:?usage: generate.sh SCRATCH_DIR OUTPUT_DIR}
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
revision=bc1c87af7a22fb3920799fa7f7a2e84f5dd9af70
base=https://raw.githubusercontent.com/darktable-org/darktable/$revision/src/common
mkdir -p "$scratch/common" "$scratch/control" "$scratch/develop"
touch "$scratch/common/darktable.h" "$scratch/common/imagebuf.h" \
  "$scratch/control/control.h" "$scratch/develop/imageop.h"
curl -fsSL "$base/dwt.c" -o "$scratch/dwt-full.c"
curl -fsSL "$base/dwt.h" -o "$scratch/dwt.h"
# The reference below the retouch path is the unrelated denoiser.
sed '/^static void dwt_denoise_vert_1ch/,$d' "$scratch/dwt-full.c" > "$scratch/dwt.c"
cc -O0 -std=c99 -I"$scratch" -include "$here/stub.h" \
  "$scratch/dwt.c" "$here/main.c" -o "$scratch/wavelet-reference"
"$scratch/wavelet-reference" 7 5 2 0 0 > "$out/darktable-7x5x2.hex"
"$scratch/wavelet-reference" 9 9 3 0 0 > "$out/darktable-9x9x3.hex"
"$scratch/wavelet-reference" 9 9 3 0 1 > "$out/darktable-9x9x3-modified.hex"
for pattern in 1 2 3 4 5 6 7 8; do
  "$scratch/wavelet-reference" 7 5 2 "$pattern" 0 > "$out/darktable-7x5x2-$pattern.hex"
done
