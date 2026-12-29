# kitty: the GPU terminal emulator (OpenGL 3.1 core through EGL on
# Wayland; llvmpipe here).  kitty is a C core (glfw, fast_data_types) that
# embeds Python (the python port) for most of its logic.
# Cross build: kitty's setup.py runs under the host python of the python
# port (same version) and builds the extension modules with the cross gcc;
# KITTY_CROSS_PLATFORM=minix tells it the target (patch): the Wayland
# backend only (no X11), no libGL (Mesa without GLX: GL comes through
# eglGetProcAddress), no -lrt/-ldl.  kitty generates its shaders (with the
# Slang compiler) and part of the kitten's Go code by running itself: the
# official Linux build of the same version does it here
# (kitty-generate.py).  The Go "kitten" helper (the kittens: icat, ssh,
# themes, diff, ..., and the internal commands kitty runs) is built with
# the go port (build-port.sh go first).  The Go modules are vendored
# (downloaded once into src/go-mod) and given MINIX support by
# patches/kitty-<version>-vendor-minix.patch: golang.org/x/sys/unix
# (= patches/golang-x-sys-0.47.0-minix.patch, see go/mkzfiles.sh), a
# polling fswatcher backend (no kqueue/inotify), go-shm in /dev/shm (as
# MINIX's shm_open), dbus.  kitty bundles the Symbols Nerd Font (fetched
# here).  Custom shaders do not work: they need slangc in MINIX.
# Compiler warnings are not errors (--ignore-compiler-warnings: GCC 13's
# false positives); checked by hand: no -Wchar-subscripts or implicit
# declarations left.
COMMENT="Fast, feature-rich, GPU based terminal emulator"
HOMEPAGE=https://sw.kovidgoyal.net/kitty/
LICENSE=gnu-gpl-v3
CATEGORIES=wayland
VERSION=0.51.1
URL=https://github.com/kovidgoyal/kitty/releases/download/v$VERSION/kitty-$VERSION.tar.xz
NF_VERSION=3.5.1
PYV=3.14
# The official Linux build, which is run here (see above): this file only.
LINUX_SHA256=d309be978f017dbdcccae175d281092fefe7c8bc64478fa620581604ab0b53c0

port_configure() {
	_t="$HERE/src/NerdFontsSymbolsOnly-$NF_VERSION.tar.xz"
	[ -f "$_t" ] || curl -sSfL -o "$_t" \
	    https://github.com/ryanoasis/nerd-fonts/releases/download/v$NF_VERSION/NerdFontsSymbolsOnly.tar.xz
	_t="$HERE/src/kitty-$VERSION-x86_64.txz"
	[ -f "$_t" ] || curl -sSfL -o "$_t" "${URL%.tar.xz}-x86_64.txz"
}
port_build() {
	# setup.py builds in its source tree: build in a copy (src/ stays
	# pristine + patch, for regen-patch.sh).
	rm -rf "$BUILD/src" "$BUILD/pkg"
	mkdir -p "$BUILD"
	cp -a "$SRC" "$BUILD/src"
	mkdir -p "$BUILD/src/fonts"
	tar -C "$BUILD/src/fonts" -xf "$HERE/src/NerdFontsSymbolsOnly-$NF_VERSION.tar.xz" \
		SymbolsNerdFontMono-Regular.ttf
	(cd "$BUILD/src" && env KITTY_CROSS_PLATFORM=minix \
		WAYLAND_SCANNER="$HOST/bin/wayland-scanner" \
		CC="$TARGET-gcc --sysroot=$SYSROOT" \
		PKGCONFIG_EXE="$TARGET-pkg-config" \
		LDFLAGS="-L$SYSROOT$PREFIX/lib -Wl,-rpath,$PREFIX/lib -Wl,-z,noexecstack" \
		"$HOST/python/bin/python$PYV" setup.py linux-package \
		--prefix="$BUILD/pkg" --skip-building-kitten \
		--python-compiler-flags="-I$SYSROOT$PREFIX/include/python$PYV" \
		--python-linker-flags="-L$SYSROOT$PREFIX/lib -lpython$PYV" \
		--disable-link-time-optimization --update-check-interval=0 \
		--ignore-compiler-warnings \
		--verbose)
	echo "$LINUX_SHA256  $HERE/src/kitty-$VERSION-x86_64.txz" | sha256sum -c -
	rm -rf "$BUILD/linux"
	mkdir -p "$BUILD/linux" "$BUILD/home"
	tar -C "$BUILD/linux" -xf "$HERE/src/kitty-$VERSION-x86_64.txz"
	(cd "$BUILD/src" && env HOME="$BUILD/home" \
		"$BUILD/linux/bin/kitty" +launch "$RECIPE_DIR/kitty-generate.py" \
		"$BUILD/linux/bin/kitty")
	cp -R "$BUILD/src/shaders" "$BUILD/pkg/lib/kitty/shaders"
	kitten_build
}
kitten_build() {
	_go="$HOST/go/bin/go"
	[ -x "$_go" ] || { echo "kitty: build-port.sh go first" >&2; exit 1; }
	(cd "$BUILD/src" &&
	 export GOTOOLCHAIN=local GOMODCACHE="$HERE/src/go-mod" \
	    GOCACHE="$BUILD/gocache" GOFLAGS= GOPATH="$BUILD/gopath" &&
	 unset GOROOT &&
	 "$_go" mod vendor &&
	 (cd vendor && patch -s -p1 < "$HERE/patches/kitty-$VERSION-vendor-minix.patch") &&
	 (cd tools/simdstring && "$_go" run generate.go) &&
	 GOOS=minix GOARCH=amd64 CGO_ENABLED=0 "$_go" build -mod=vendor \
	    -ldflags "-X github.com/kovidgoyal/kitty.VCSRevision= -s -w" \
	    -o "$BUILD/pkg/bin/kitten" ./tools/cmd)
}
port_install() {
	cp -a "$BUILD/pkg/." "$DESTDIR$PREFIX/"
	# kitty sets TERMINFO to lib/kitty/terminfo (ncurses format); NetBSD's
	# libterminfo reads TERMINFO=<path> as the database <path>.cdb: compile
	# it with the OS tooldir's tic (-x: kitty's extended capabilities).
	for _tic in "$HERE"/../obj.docker.$ARCH/tooldir.*/bin/nbtic; do :; done
	"$_tic" -x -o "$DESTDIR$PREFIX/lib/kitty/terminfo.cdb" \
		"$SRC/terminfo/kitty.terminfo"
	chmod 644 "$DESTDIR$PREFIX/lib/kitty/terminfo.cdb"
}
