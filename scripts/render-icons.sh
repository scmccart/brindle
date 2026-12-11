#!/bin/sh
# Renders assets/brindle.svg, and the background indicator's glyphs in
# assets/tray/, into the Windows icons, which are committed:
#
#   assets/windows/brindle.ico      8 sizes, 16 to 256 px, each stored as PNG
#   assets/windows/brindle-256.png  the toast icon (the AUMID's IconUri)
#   assets/windows/brindle-tray-{light,dark}[-attention].ico
#                                   the notification area's glyphs, 6 sizes,
#                                   16 to 48 px: light for a dark taskbar,
#                                   dark for a light one, with the dot
#                                   (brindle-tray-attention.svg) or without
#
# Re-run it after changing an SVG; CI fails while an SVG is newer in git
# history than its .ico. It renders with rsvg-convert, resvg or ImageMagick,
# whichever is installed first, and runs under Git Bash on Windows or on
# Linux.
set -eu

cd "$(dirname "$0")/.."
out=assets/windows
sizes="16 20 24 32 40 48 64 256"
tray_sizes="16 20 24 32 40 48"

# render SIZE SVG PNG
if command -v rsvg-convert >/dev/null; then
    render() { rsvg-convert -w "$1" -h "$1" -o "$3" "$2"; }
elif command -v resvg >/dev/null; then
    render() { resvg -w "$1" -h "$1" "$2" "$3"; }
elif command -v magick >/dev/null; then
    # ImageMagick reads an SVG at 96 dpi, so this density (from its width in
    # units: 512 for Brindle's icon, 384 for the glyphs) rasterizes it at the
    # target size instead of scaling a render. No date chunks, so unchanged
    # renders stay byte-identical.
    render() {
        units=$(sed -n 's/.*viewBox="[0-9.]* [0-9.]* \([0-9.]*\) .*/\1/p' "$2" | head -n 1)
        magick -background none -density "$(awk "BEGIN { print 96 * $1 / ${units:-512} }")" "$2" \
            -define png:exclude-chunks=date,time -strip "png32:$3"
    }
else
    echo "render-icons.sh: install rsvg-convert, resvg or ImageMagick (magick)" >&2
    exit 1
fi

# Relative, because Git Bash's /tmp means nothing to a native magick.exe.
mkdir -p target
tmp=$(mktemp -d target/render-icons.XXXXXX)
trap 'rm -rf "$tmp"' EXIT

# Little-endian bytes, through octal escapes for printf.
le() { # value, byte count
    v=$1 n=$2
    while [ "$n" -gt 0 ]; do
        printf "\\$(printf %03o $((v & 255)))"
        v=$((v >> 8)) n=$((n - 1))
    done
}

# ico SVG ICO SIZES: renders SVG at each of SIZES into DIR/SIZE.png
# ($tmp/<name>/), then writes the ICONDIR, one 16-byte ICONDIRENTRY per image
# (a width or height of 0 means 256), and the PNGs in the same order.
ico() {
    dir=$tmp/$(basename "$2" .ico)
    mkdir -p "$dir"
    for size in $3; do
        render "$size" "$1" "$dir/$size.png"
    done
    count=$(echo $3 | wc -w)
    offset=$((6 + 16 * count))
    {
        le 0 2; le 1 2; le "$count" 2
        for size in $3; do
            bytes=$(wc -c <"$dir/$size.png")
            le $((size & 255)) 1; le $((size & 255)) 1; le 0 1; le 0 1
            le 1 2; le 32 2; le "$bytes" 4; le "$offset" 4
            offset=$((offset + bytes))
        done
        for size in $3; do
            cat "$dir/$size.png"
        done
    } >"$2"
    echo "wrote $2 ($count sizes)"
}

ico assets/brindle.svg "$out/brindle.ico" "$sizes"
cp "$tmp/brindle/256.png" "$out/brindle-256.png"
echo "wrote $out/brindle-256.png"

# The glyphs are drawn in the ColorScheme-Text colour, which Linux panels
# replace; Windows gets one render per taskbar theme.
for glyph in brindle-tray brindle-tray-attention; do
    suffix=${glyph#brindle-tray}
    for theme in light:#ffffff dark:#1c1c1c; do
        name=${theme%%:*} colour=${theme#*:}
        sed "s/#2e3436/$colour/" "assets/tray/$glyph.svg" >"$tmp/$glyph-$name.svg"
        ico "$tmp/$glyph-$name.svg" "$out/brindle-tray-$name$suffix.ico" "$tray_sizes"
    done
done
