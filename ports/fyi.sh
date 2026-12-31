# fyi: sends desktop notifications, notify-send without glib.
COMMENT="Command-line tool to send desktop notifications"
HOMEPAGE=https://codeberg.org/dnkl/fyi
LICENSE=mit
CATEGORIES=wayland
VERSION=1.0.4
URL=https://codeberg.org/dnkl/fyi/archive/$VERSION.tar.gz
TARBALL=fyi-$VERSION.tar.gz
SRCNAME=fyi
EXTRA_CFLAGS="-Wno-error=char-subscripts"
MESON_OPTS="-Ddocs=disabled"
