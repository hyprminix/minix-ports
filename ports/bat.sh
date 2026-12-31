# bat: shows files with colors (Rust; the oniguruma C library from its crate).
COMMENT="cat with syntax highlighting"
HOMEPAGE=https://github.com/sharkdp/bat
LICENSE="mit OR apache-2.0"
CATEGORIES=textproc
VERSION=0.27.0
URL=https://static.crates.io/crates/bat/bat-$VERSION.crate
TARBALL=bat-$VERSION.crate
CARGO_BINS=bat
CARGO_ARGS=""
port_configure() { cargo_configure; }
# mio (the key input of the built-in pager): with poll() and a pipe, MINIX
# has no kqueue.
port_build() {
	RUST_CFG="--cfg mio_unsupported_force_poll_poll --cfg mio_unsupported_force_waker_pipe" \
	    cargo_build
}
port_install() { cargo_install; }
