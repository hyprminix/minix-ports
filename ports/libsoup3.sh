# libsoup 3: HTTP client library (WebKit's network process).  HTTP/2
# through nghttp2, cookies/HSTS in sqlite3, public suffixes from libpsl.
# TLS comes from glib-networking (GIO module) at run time.  No GSSAPI,
# NTLM, Brotli, Zstandard, sysprof, introspection, Vala, docs or tests.
COMMENT="HTTP client and server library for GLib"
HOMEPAGE=https://libsoup.org/
LICENSE=gnu-lgpl-v2.1
CATEGORIES="net www"
DEPENDS=glib-networking
VERSION=3.8.2
PKGREVISION=1
URL=https://download.gnome.org/sources/libsoup/3.8/libsoup-$VERSION.tar.xz
SRCNAME=libsoup-$VERSION
EXTRA_CFLAGS="-D_NETBSD_SOURCE"
MESON_OPTS="-Dgssapi=disabled -Dntlm=disabled -Dbrotli=disabled -Dzstd=disabled -Dtls_check=false -Dintrospection=disabled -Dvapi=disabled -Ddocs=disabled -Dtests=false -Dautobahn=disabled -Dsysprof=disabled -Dpkcs11_tests=disabled"
