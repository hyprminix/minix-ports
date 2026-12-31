# fcft: font loading and glyph rasterization (freetype + fontconfig +
# pixman) for foot and fuzzel (needs >= 3.3.1).  No text shaping (no harfbuzz/utf8proc), no SVG glyphs.  Uses C11
# <threads.h> (MINIX: from libpthread since Phase 13.4).
COMMENT="Font loading and glyph rasterization library"
HOMEPAGE=https://codeberg.org/dnkl/fcft
LICENSE=mit
CATEGORIES=fonts
VERSION=3.4.1
URL=https://codeberg.org/dnkl/fcft/archive/$VERSION.tar.gz
TARBALL=fcft-$VERSION.tar.gz
SRCNAME=fcft
MESON_OPTS="-Dsvg-backend=none -Ddocs=disabled -Dgrapheme-shaping=disabled -Drun-shaping=disabled -Dexamples=false"
