# JetBrains Mono with the icons of Nerd Fonts: HyprMinix's font for the bar,
# the menu and the terminals.  Regular, bold, italic and bold italic of the
# "NerdFont" variant (icons may be wider than a cell; the terminals and the
# bar cope); not the no-ligature, single-width and proportional ones.
COMMENT="JetBrains Mono monospace font with icons (Nerd Fonts)"
HOMEPAGE=https://www.nerdfonts.com/
LICENSE=ofl-v1.1
CATEGORIES=fonts
VERSION=3.5.1
URL=https://github.com/ryanoasis/nerd-fonts/releases/download/v$VERSION/JetBrainsMono.tar.xz
TARBALL=JetBrainsMono-nerd-$VERSION.tar.xz
SHA256=04d5e8f903693f9dd13e16f867e994834e681eb3c72c0d337a770dcda09010cf
# The archive has no top directory: port_install unpacks it itself.
LOCAL=yes
LOCAL_SRC=$HERE/ports

port_configure() {
	_t="$HERE/src/$TARBALL"
	[ -f "$_t" ] || curl -sSfL -o "$_t" "$URL"
	echo "$SHA256  $_t" | sha256sum -c -
}
port_build() { :; }
port_install() {
	_d="$DESTDIR$PREFIX/share/fonts/jetbrains-mono-nerd"
	mkdir -p "$_d"
	tar -C "$_d" -xf "$HERE/src/$TARBALL" OFL.txt \
	    JetBrainsMonoNerdFont-Regular.ttf JetBrainsMonoNerdFont-Bold.ttf \
	    JetBrainsMonoNerdFont-Italic.ttf JetBrainsMonoNerdFont-BoldItalic.ttf
	chmod 644 "$_d"/*
}
