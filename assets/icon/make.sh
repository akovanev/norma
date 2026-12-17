#!/bin/sh
# Makes every file of the icon from `draw.swift` (macOS only: swift, sips).
#
#     sh assets/icon/make.sh
#
# orion.png      1024 pixels, what the others are made from
# orion-512.png  what the app shows in the Dock on macOS (`app/icon.rs`)
# orion.ico      what the Windows executable carries (`build.rs`)
set -e
cd "$(dirname "$0")"
swift draw.swift orion.png
sips -z 512 512 orion.png --out orion-512.png >/dev/null

tmp=$(mktemp -d)
for size in 16 24 32 48 64 128 256; do
    sips -z $size $size orion.png --out "$tmp/$size.png" >/dev/null
done
# An .ico is a list of pictures; each may be a PNG file as it is.
python3 - "$tmp" orion.ico <<'PY'
import struct, sys
folder, out = sys.argv[1], sys.argv[2]
sizes = [16, 24, 32, 48, 64, 128, 256]
images = [open(f"{folder}/{size}.png", "rb").read() for size in sizes]
offset = 6 + 16 * len(sizes)
head = struct.pack("<HHH", 0, 1, len(sizes))
for size, image in zip(sizes, images):
    head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(image), offset)
    offset += len(image)
open(out, "wb").write(head + b"".join(images))
PY
rm -r "$tmp"
