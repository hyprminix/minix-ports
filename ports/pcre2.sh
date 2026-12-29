# pcre2: Perl-compatible regular expressions for glib.  Only the 8-bit
# library, with Unicode support; no JIT or readline dependency.
COMMENT="Perl compatible regular expressions library"
HOMEPAGE=https://www.pcre.org/
LICENSE=modified-bsd
CATEGORIES=textproc
VERSION=10.50
URL=https://github.com/PCRE2Project/pcre2/releases/download/pcre2-$VERSION/pcre2-$VERSION.tar.bz2

port_configure() {
	autotools_configure --enable-shared --disable-static \
		--enable-pcre2-8 --enable-unicode \
		--disable-pcre2-16 --disable-pcre2-32 --disable-jit \
		--disable-pcre2test-libreadline
	# libtool does not know MINIX: configure takes it for a system without
	# shared libraries (autotools_configure corrects libtool afterwards),
	# and the functions would be hidden in the shared library.
	sed -i 's/^#define PCRE2_STATIC 1/\/* #undef PCRE2_STATIC *\//
		s/^.*#undef PCRE2POSIX_SHARED.*/#define PCRE2POSIX_SHARED 1/' \
		"$BUILD/obj/src/config.h"
	sed -i 's/-DPCRE2_STATIC//' "$BUILD/obj/Makefile" "$BUILD/obj/pcre2-config" "$BUILD/obj"/*.pc
}
port_build() { autotools_build; }
port_install() { autotools_install; }
