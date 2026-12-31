# fnott: notification daemon, by the author of foot and fuzzel.  Needs a
# session bus (dbus-daemon of the port dbus).
COMMENT="Notification daemon for Wayland"
HOMEPAGE=https://codeberg.org/dnkl/fnott
LICENSE="mit AND zlib"
CATEGORIES=wayland
VERSION=1.9.0
URL=https://codeberg.org/dnkl/fnott/archive/$VERSION.tar.gz
TARBALL=fnott-$VERSION.tar.gz
SRCNAME=fnott
# <ctype.h> macros index a table, as for foot.
EXTRA_CFLAGS="-Wno-error=char-subscripts -D_OPENBSD_SOURCE"
MESON_OPTS="-Ddocs=disabled -Dsystem-nanosvg=disabled"
