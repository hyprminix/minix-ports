# swaylock: screen locker (ext-session-lock).  No PAM on MINIX: the password
# is checked by libexec/checkpw, a small set-user-ID program of the patch;
# swaylock itself runs as the user.  No gdk-pixbuf: PNG pictures only.
COMMENT="Screen locker for Wayland"
HOMEPAGE=https://github.com/swaywm/swaylock
LICENSE=mit
CATEGORIES="wayland security"
VERSION=1.8.6
URL=https://github.com/swaywm/swaylock/archive/refs/tags/v$VERSION.tar.gz
TARBALL=swaylock-$VERSION.tar.gz
# SA_RESTART is hidden behind _POSIX_C_SOURCE otherwise.
EXTRA_CFLAGS="-D_NETBSD_SOURCE"
MESON_OPTS="-Dpam=disabled -Dgdk-pixbuf=disabled -Dman-pages=disabled
 -Dlibexecdir=libexec -Dzsh-completions=false -Dbash-completions=false
 -Dfish-completions=false"
