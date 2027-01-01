# fzf: fuzzy finder, in Go (go port: build-port.sh go first).  Its modules
# are fetched by "go mod vendor" (checked against go.sum); then they get
# minix support: golang.org/x/sys/unix as in the Go port (the patch for
# 0.47.0 applies), build tags for go-isatty and x/term (go/addminix.py).
# The patch: newer x/sys and x/text, Ctrl+R in bash without /dev/fd, and
# reading the terminal again after a signal (fzf ended with status 2).
COMMENT="Command-line fuzzy finder"
HOMEPAGE=https://junegunn.github.io/fzf/
LICENSE=mit
CATEGORIES=textproc
VERSION=0.77.0
PKGREVISION=1
URL=https://github.com/junegunn/fzf/archive/refs/tags/v$VERSION.tar.gz
TARBALL=fzf-$VERSION.tar.gz

fzf_go() {
	(cd "$BUILD/src" && env -u GOROOT GOTOOLCHAIN=local GOFLAGS= \
		GOPATH="$BUILD/gopath" GOCACHE="$BUILD/gocache" "$@")
}
port_configure() {
	[ -x "$HOST/go/bin/go" ] || { echo "fzf: build-port.sh go first" >&2; exit 1; }
	[ -f "$BUILD/src/vendor/.minix" ] && return
	mkdir -p "$BUILD/src"
	rsync -a --delete --exclude /vendor "$SRC/" "$BUILD/src/"
	fzf_go "$HOST/go/bin/go" mod vendor -modcacherw
	(cd "$BUILD/src/vendor" &&
	patch -d golang.org/x/sys -p1 -s < "$HERE/patches/golang-x-sys-0.47.0-minix.patch" &&
	python3 "$HERE/go/addminix.py" github.com/mattn/go-isatty/isatty_bsd.go \
		golang.org/x/term/term_unix_bsd.go \
		golang.org/x/term/term_unix.go \
		golang.org/x/term/term_unsupported.go)
	touch "$BUILD/src/vendor/.minix"
}
port_build() {
	fzf_go env GOOS=minix GOARCH=amd64 CGO_ENABLED=0 \
		"$HOST/go/bin/go" build -mod=vendor -trimpath \
		-ldflags "-s -w -X main.version=$VERSION -X main.revision=minix-ports" \
		-o "$BUILD/fzf" .
}
port_install() {
	install -d "$DESTDIR$PREFIX/bin" "$DESTDIR$PREFIX/share/fzf" \
	    "$DESTDIR$PREFIX/share/man/man1"
	install -m 755 "$BUILD/fzf" "$DESTDIR$PREFIX/bin/fzf"
	install -m 644 "$SRC/shell/completion.bash" "$SRC/shell/key-bindings.bash" \
	    "$DESTDIR$PREFIX/share/fzf/"
	install -m 644 "$SRC/man/man1/fzf.1" "$DESTDIR$PREFIX/share/man/man1/"
}
