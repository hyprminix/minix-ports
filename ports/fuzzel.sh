# fuzzel: application launcher and menu for Wayland (layer shell), by the
# author of foot; HyprMinix's menu is `fuzzel --dmenu`.  PNG icons through
# libpng, SVG ones through the bundled nanosvg; no cairo.
# No manual pages (scdoc).
COMMENT="Application launcher and dmenu-style menu for Wayland"
HOMEPAGE=https://codeberg.org/dnkl/fuzzel
LICENSE="mit AND zlib"
CATEGORIES=wayland
VERSION=1.15.1
URL=https://codeberg.org/dnkl/fuzzel/archive/$VERSION.tar.gz
TARBALL=fuzzel-$VERSION.tar.gz
SRCNAME=fuzzel
# <ctype.h> macros index a table, as for foot.  _OPENBSD_SOURCE: reallocarray().
EXTRA_CFLAGS="-Wno-error=char-subscripts -D_OPENBSD_SOURCE"
MESON_OPTS="-Denable-cairo=disabled -Dpng-backend=libpng -Dsvg-backend=nanosvg"
