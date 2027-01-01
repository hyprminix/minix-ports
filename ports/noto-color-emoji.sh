# Noto Color Emoji: the emoji of Android, as bitmaps (CBDT) that FreeType draws;
# up to Unicode 17.  For the terminals, the menu and web pages.  The .conf
# beside this file takes the same characters out of DejaVu, which comes first.
COMMENT="Color emoji font"
HOMEPAGE=https://github.com/googlefonts/noto-emoji
LICENSE=ofl-v1.1
CATEGORIES=fonts
DEPENDS=fontconfig
VERSION=2.051
URL=https://github.com/googlefonts/noto-emoji/raw/v$VERSION/fonts/NotoColorEmoji.ttf
URL2=https://github.com/googlefonts/noto-emoji/raw/v$VERSION/fonts/LICENSE
TARBALL=NotoColorEmoji-$VERSION.ttf
SHA256=72a635cb3d2f3524c51620cdde406b217204e8a6a06c6a096ff8ed4b5fd6e27b
SHA256_2=6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2
# No archive: port_install copies the files.
LOCAL=yes
LOCAL_SRC=$HERE/ports

port_configure() {
	_t="$HERE/src/$TARBALL"
	[ -f "$_t" ] || curl -sSfL -o "$_t" "$URL"
	[ -f "$_t.LICENSE" ] || curl -sSfL -o "$_t.LICENSE" "$URL2"
	printf '%s  %s\n' "$SHA256" "$_t" "$SHA256_2" "$_t.LICENSE" | sha256sum -c -
}
port_build() { :; }
port_install() {
	_d="$DESTDIR$PREFIX/share/fonts/noto-color-emoji"
	mkdir -p "$_d"
	install -m 644 "$HERE/src/$TARBALL" "$_d/NotoColorEmoji.ttf"
	install -m 644 "$HERE/src/$TARBALL.LICENSE" "$_d/LICENSE"
	install -d "$DESTDIR$PREFIX/etc/fonts/conf.d"
	install -m 644 "$HERE/ports/noto-color-emoji.conf" \
	    "$DESTDIR$PREFIX/etc/fonts/conf.d/75-noto-color-emoji.conf"
}
