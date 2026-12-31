# starship: the shell prompt (Rust).  Without battery and notify: MINIX has
# neither battery information nor needs a second notification client.
COMMENT="Fast prompt for any shell"
HOMEPAGE=https://starship.rs/
LICENSE="isc"
CATEGORIES=shells
VERSION=1.28.1
URL=https://static.crates.io/crates/starship/starship-$VERSION.crate
TARBALL=starship-$VERSION.crate
CARGO_BINS=starship
CARGO_ARGS="--no-default-features"
port_configure() { cargo_configure; }
port_build() { cargo_build; }
port_install() { cargo_install; }
