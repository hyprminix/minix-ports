# yazi: file manager for the terminal (Rust; Lua 5.5 and the oniguruma C
# library from their crates).  Without jemalloc, and it looks at the folders
# once a second: MINIX has no file system events (the patches of yazi and of
# the notify crate).
COMMENT="Terminal file manager with previews"
HOMEPAGE=https://yazi-rs.github.io
LICENSE=mit
CATEGORIES=sysutils
VERSION=26.9.1
URL=https://github.com/sxyazi/yazi/archive/refs/tags/v$VERSION.tar.gz
TARBALL=yazi-$VERSION.tar.gz
CARGO_BINS="yazi ya"
CARGO_ARGS="-p yazi-fm -p yazi-cli"
port_configure() { cargo_configure; }
# mio: with poll() and a pipe, MINIX has no kqueue.  The MINIX std unwinds
# on a panic.
port_build() {
	RUST_CFG="--cfg mio_unsupported_force_poll_poll --cfg mio_unsupported_force_waker_pipe" \
	    YAZI_NO_GITCL=1 CARGO_PROFILE_RELEASE_PANIC=unwind cargo_build
}
port_install() { cargo_install; }
