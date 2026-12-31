# eza: ls with colors, icons and git states (Rust; libgit2 from its crate).
COMMENT="Modern replacement for ls"
HOMEPAGE=https://github.com/eza-community/eza
LICENSE="eupl-v1.2"
CATEGORIES=sysutils
VERSION=0.23.5
URL=https://static.crates.io/crates/eza/eza-$VERSION.crate
TARBALL=eza-$VERSION.crate
CARGO_BINS=eza
CARGO_ARGS="--features vendored-libgit2"
port_configure() { cargo_configure; }
# The MINIX std unwinds on a panic.
port_build() { CARGO_PROFILE_RELEASE_PANIC=unwind cargo_build; }
port_install() { cargo_install; }
