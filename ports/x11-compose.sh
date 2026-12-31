# The Compose table of libX11 for UTF-8 locales: libxkbcommon reads it (from
# share/X11/locale) for dead keys (´ + e: é) and the Compose key in foot,
# kitty, fuzzel and others.  Only that data; libX11 itself is not built.
COMMENT="Dead key and Compose key table for UTF-8 locales"
HOMEPAGE=https://www.x.org/
LICENSE=mit
CATEGORIES=x11
VERSION=1.8.14
URL=https://xorg.freedesktop.org/archive/individual/lib/libX11-$VERSION.tar.xz
SRCNAME=libX11-$VERSION

port_configure() { :; }
port_build() { :; }
port_install() {
	_d="$DESTDIR$PREFIX/share/X11/locale"
	mkdir -p "$_d/en_US.UTF-8"
	# What libX11's Makefile does with the C preprocessor.
	awk '/^\/[*]/ { c = 1 } !c { sub(/^XCOMM/, "#"); print } /[*]\/$/ { c = 0 }' \
	    "$SRC/nls/en_US.UTF-8/Compose.pre" > "$_d/en_US.UTF-8/Compose"
	echo "en_US.UTF-8/Compose: en_US.UTF-8" > "$_d/compose.dir"
	: > "$_d/locale.alias"
	cp "$SRC/COPYING" "$_d/COPYING"
}
