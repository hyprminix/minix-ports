# SQLite 3: libsoup's cookie and HSTS databases, WebKit's storage.  The
# amalgamation tarball; the shell without readline, no TCL.  Since 3.49 its
# configure is autosetup, not autoconf: it leaves out what the options do
# not name (FTS4, FTS5, R-Tree and GeoPoly were on before), the soname
# must be asked for, and the shell is linked without LDFLAGS, only with
# LDFLAGS.readline.
COMMENT="SQL database engine in a C library"
HOMEPAGE=https://www.sqlite.org/
LICENSE=public-domain
CATEGORIES=databases
VERSION=3.55.0
PKGREVISION=1
URL=https://www.sqlite.org/2026/sqlite-autoconf-3550000.tar.gz
SRCNAME=sqlite-autoconf-3550000
TARBALL=sqlite-autoconf-3550000.tar.gz

port_configure() {
	if [ ! -f "$BUILD/obj/Makefile" ]; then
		mkdir -p "$BUILD/obj"
		(cd "$BUILD/obj" && CC_FOR_BUILD=cc \
			CC="$TARGET-gcc --sysroot=$SYSROOT" \
			AR="$TARGET-ar" \
			CFLAGS="-O2" \
			CPPFLAGS="-I$SYSROOT$PREFIX/include" \
			LDFLAGS="-L$SYSROOT$PREFIX/lib -Wl,-rpath,$PREFIX/lib -Wl,-z,noexecstack" \
			"$SRC/configure" \
			--host="$TARGET" --build="$(cc -dumpmachine)" \
			--prefix="$PREFIX" --libdir="$PREFIX/lib" \
			--soname=legacy --disable-static --disable-static-shell \
			--disable-readline --disable-rpath \
			--fts4 --fts5 --rtree --geopoly)
	fi
}
port_build() {
	make -C "$BUILD/obj" -j"$(nproc)" \
		LDFLAGS.readline="-Wl,-rpath,$PREFIX/lib -Wl,-z,noexecstack"
}
port_install() { autotools_install; }
