# glib: core application utility library (pango).  Tests, documentation,
# translations, tracing, and platform-specific optional features are omitted.
COMMENT="Core application library for C (GLib, GObject, GIO)"
HOMEPAGE=https://gitlab.gnome.org/GNOME/glib
LICENSE=gnu-lgpl-v2.1
CATEGORIES=devel
VERSION=2.90.3
PKGREVISION=2
URL=https://download.gnome.org/sources/glib/2.90/glib-$VERSION.tar.xz
# MINIX's ucontext.h needs the BSD namespace for stack_t.
EXTRA_CFLAGS="-D_NETBSD_SOURCE"
# Fallback subprojects the host build downloads into the source tree.
REGEN_EXCLUDE="libffi-3.5.2 pcre2-10.46 zlib-1.3.1 packagecache"
MESON_OPTS="-Dtests=false -Dinstalled_tests=false -Ddocumentation=false -Dman-pages=disabled -Dintrospection=disabled -Dnls=disabled -Dselinux=disabled -Dlibmount=disabled -Dlibelf=disabled -Dxattr=false -Ddtrace=disabled -Dsystemtap=disabled -Dsysprof=disabled -Doss_fuzz=disabled -Dforce_posix_threads=true"

# Other GNOME cross builds need these as build-machine programs.  Static host
# libraries avoid depending on a host-side GLib installation or runtime path.
port_configure() {
	host_meson -Ddefault_library=static \
		--force-fallback-for=pcre2,libffi,zlib $MESON_OPTS
	if [ ! -f "$BUILD/obj/build.ninja" ]; then
		meson setup "$BUILD/obj" "$SRC" \
			--cross-file "$BUILD/meson-minix.txt" \
			--prefix="$PREFIX" --libdir=lib --buildtype=release \
			-Dbuild.pkg_config_path="$HOST/lib/pkgconfig" \
			-Ddefault_library=shared $MESON_OPTS
	fi
}
