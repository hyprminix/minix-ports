# grim: takes screenshots (wlr-screencopy); PNG and PPM, no JPEG.
COMMENT="Screenshot tool for Wayland compositors"
HOMEPAGE=https://gitlab.freedesktop.org/emersion/grim
LICENSE=mit
CATEGORIES="wayland graphics"
VERSION=1.5.0
URL=https://gitlab.freedesktop.org/emersion/grim/-/archive/v$VERSION/grim-v$VERSION.tar.gz
TARBALL=grim-$VERSION.tar.gz
SRCNAME=grim-v$VERSION
MESON_OPTS="-Djpeg=disabled -Dman-pages=disabled"
