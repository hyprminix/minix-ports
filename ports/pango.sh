# pango: text layout and rendering, using fontconfig, freetype, and cairo.
# Xft, libthai, introspection, documentation, and installed tests are omitted.
COMMENT="Text layout and rendering library"
HOMEPAGE=https://www.gtk.org/docs/architecture/pango
LICENSE=gnu-lgpl-v2.1
CATEGORIES="graphics textproc"
VERSION=1.58.3
URL=https://download.gnome.org/sources/pango/1.58/pango-$VERSION.tar.xz
EXTRA_CFLAGS="-D_NETBSD_SOURCE"
MESON_OPTS="-Ddocumentation=false -Dintrospection=disabled -Dbuild-testsuite=false -Dbuild-examples=false -Dfontconfig=enabled -Dfreetype=enabled -Dcairo=enabled -Dxft=disabled -Dlibthai=disabled -Dsysprof=disabled"
