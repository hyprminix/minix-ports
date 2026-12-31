# zoxide: cd that remembers where you have been (Rust).
COMMENT="Smarter cd command that remembers your directories"
HOMEPAGE=https://github.com/ajeetdsouza/zoxide
LICENSE="mit"
CATEGORIES=sysutils
VERSION=0.11.0
URL=https://static.crates.io/crates/zoxide/zoxide-$VERSION.crate
TARBALL=zoxide-$VERSION.crate
CARGO_BINS=zoxide
CARGO_ARGS=""
port_configure() { cargo_configure; }
port_build() { cargo_build; }
port_install() { cargo_install; }
