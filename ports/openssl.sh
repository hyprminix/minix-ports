# openssl: TLS for curl/git (Phase 10).  The base system has its own, also 3.5
# since December 2026 (/usr/lib/libssl.so.16); this one can be updated without
# a new system.  It is /usr/pkg/lib/libssl.so.3, with headers in
# /usr/pkg/include, which the ports' -I/-L order puts before the base ones.
# Threads on (kernel threads since MINIX Phase 13.5); no-async: no ucontext
# switching wanted; no-secure-memory: no mlock; no-dgram (so no DTLS/QUIC): MINIX has
# IP_PKTINFO without ipi_spec_dst.  Configuration dir /usr/pkg/etc/ssl
# (cert.pem there comes from the ca-certificates port).
COMMENT="TLS and cryptography toolkit"
HOMEPAGE=https://www.openssl.org/
LICENSE=apache-2.0
CATEGORIES=security
DEPENDS=ca-certificates
VERSION=3.5.10
PKGREVISION=2
URL=https://github.com/openssl/openssl/releases/download/openssl-$VERSION/openssl-$VERSION.tar.gz

case "$ARCH" in
	i386) OPENSSL_TARGET=BSD-x86-elf ;;
	amd64) OPENSSL_TARGET=BSD-x86_64 ;;
esac

port_configure() {
	if [ ! -f "$BUILD/obj/Makefile" ]; then
		mkdir -p "$BUILD/obj"
		(cd "$BUILD/obj" && CC=gcc perl "$SRC/Configure" "$OPENSSL_TARGET" \
			--cross-compile-prefix="$TARGET-" \
			--prefix="$PREFIX" --libdir=lib \
			--openssldir="$PREFIX/etc/ssl" \
			shared no-async no-secure-memory no-tests \
			no-docs no-engine no-afalgeng no-dgram no-ui-console \
			--sysroot="$SYSROOT" \
			-Wl,-rpath,"$PREFIX/lib" -Wl,-z,noexecstack)
	fi
}
port_build() { make -C "$BUILD/obj" -j"$(nproc)"; }
port_install() {
	make -C "$BUILD/obj" install_sw install_ssldirs DESTDIR="$DESTDIR"
}
