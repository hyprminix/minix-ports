# btop: resource monitor.  Uses its NetBSD code; the patch adds what MINIX
# does differently (processor name from /proc/cpuinfo, memory figures, no
# sensors, battery or disk counters).
COMMENT="Monitor of system resources"
HOMEPAGE=https://github.com/aristocratos/btop
LICENSE=apache-2.0
CATEGORIES=sysutils
VERSION=1.4.8
URL=https://github.com/aristocratos/btop/archive/refs/tags/v$VERSION.tar.gz
TARBALL=btop-$VERSION.tar.gz

btop_make() {
	make -C "$BUILD/obj" GIT_COMMIT= PLATFORM=netbsd ARCH=x86_64 PREFIX="$PREFIX" \
	    CXX="$TARGET-g++ --sysroot=$SYSROOT" LTO= STRIP=true \
	    ADDFLAGS="-Wl,-rpath,$PREFIX/lib -Wl,-z,noexecstack" "$@"
}
port_configure() { mkdir -p "$BUILD/obj"; rsync -a "$SRC/" "$BUILD/obj/"; }
port_build() { btop_make THREADS="$(nproc)"; }
port_install() {
	btop_make install DESTDIR="$DESTDIR"
	rm -rf "$DESTDIR$PREFIX/share/applications/btop.desktop" \
	    "$DESTDIR$PREFIX/share/icons/hicolor"/*/apps/btop.*
}
