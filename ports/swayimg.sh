# swayimg: image viewer, one picture or a gallery of a folder.  4.7 is the
# last version in C; 5.x has its settings in Lua.  Without inotify (MINIX has no
# file system events): F5 reads a changed picture again.
COMMENT="Image viewer for Wayland"
HOMEPAGE=https://github.com/artemsen/swayimg
LICENSE=mit
CATEGORIES="graphics wayland"
VERSION=4.7
URL=https://github.com/artemsen/swayimg/archive/refs/tags/v$VERSION.tar.gz
TARBALL=swayimg-$VERSION.tar.gz
EXTRA_CFLAGS="-D_NETBSD_SOURCE"
MESON_OPTS="-Dversion=$VERSION -Djpeg=enabled -Dpng=enabled -Dwebp=enabled
 -Dwayland=enabled -Dexr=disabled -Dgif=disabled -Dheif=disabled
 -Davif=disabled -Djxl=disabled -Dsvg=disabled -Dtiff=disabled
 -Dsixel=disabled -Draw=disabled -Dexif=disabled -Dcompositor=disabled
 -Ddrm=disabled -Dbash=disabled -Dzsh=disabled -Dtests=disabled"
