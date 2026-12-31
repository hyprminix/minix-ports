# swayidle: runs commands when nobody used the computer for a while
# (ext-idle-notify).  No logind.
COMMENT="Idle management daemon for Wayland"
HOMEPAGE=https://github.com/swaywm/swayidle
LICENSE=mit
CATEGORIES=wayland
VERSION=1.9.1
URL=https://github.com/swaywm/swayidle/archive/refs/tags/v$VERSION.tar.gz
TARBALL=swayidle-$VERSION.tar.gz
MESON_OPTS="-Dlogind=disabled -Dman-pages=disabled -Dzsh-completions=false
 -Dbash-completions=false -Dfish-completions=false"
