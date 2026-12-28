# zlib: the base system's was 1.2.3 (2005) until MINIX 4.0.4, too old for
# curl and git (Phase 10).  /usr/pkg/lib/libz.so.1 shadows the
# base /usr/lib/libz.so.1 for the ports only (RPATH /usr/pkg/lib).
COMMENT="General purpose data compression library"
HOMEPAGE=https://zlib.net/
LICENSE=zlib
CATEGORIES="devel archivers"
VERSION=1.4
PKGREVISION=1
URL=https://github.com/madler/zlib/releases/download/v$VERSION/zlib-$VERSION.tar.xz

port_configure() {
	if [ ! -f "$BUILD/obj/Makefile" ]; then
		mkdir -p "$BUILD/obj"
		(cd "$BUILD/obj" && CHOST="$TARGET" \
			CC="$TARGET-gcc --sysroot=$SYSROOT" \
			LDSHARED="$TARGET-gcc --sysroot=$SYSROOT -shared -Wl,-soname,libz.so.1 -Wl,-z,noexecstack" \
			"$SRC/configure" --prefix="$PREFIX")
	fi
}
port_build() { make -C "$BUILD/obj" -j"$(nproc)"; }
port_install() { make -C "$BUILD/obj" install DESTDIR="$DESTDIR"; }
