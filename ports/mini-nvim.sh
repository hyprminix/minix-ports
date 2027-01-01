# mini.nvim: file finder, explorer, status line, key hints, completion and
# more for Neovim, in plain Lua (no LuaJIT needed).  Not active by itself:
# `:packadd mini.nvim`, then require('mini.pick').setup() ...
# The patch: mini.diff waits for all output of git, not only for its end.
COMMENT="Collection of small Neovim plugins"
HOMEPAGE=https://nvim-mini.org/mini.nvim/
LICENSE=mit
CATEGORIES=editors
DEPENDS=neovim
VERSION=0.19.0
PKGREVISION=1
URL=https://github.com/nvim-mini/mini.nvim/archive/refs/tags/v$VERSION.tar.gz
TARBALL=mini.nvim-$VERSION.tar.gz
SRCNAME=mini.nvim-$VERSION

port_configure() { :; }
port_build() { :; }
port_install() {
	_d="$DESTDIR$PREFIX/share/nvim/runtime/pack/dist/opt/mini.nvim"
	mkdir -p "$_d"
	for _x in lua plugin colors doc LICENSE; do
		[ ! -e "$SRC/$_x" ] || cp -R "$SRC/$_x" "$_d/"
	done
	find "$_d" -type d -exec chmod 755 {} +
	find "$_d" -type f -exec chmod 644 {} +
}
