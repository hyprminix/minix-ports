# D-Bus: the client library, the message bus and its tools.  Only a session
# bus is used (notifications of the desktop: fnott); nothing starts a system
# bus.  The daemon knows its clients by getpeereid(3).  Expat is that of the
# base system.
COMMENT="D-Bus message bus system"
HOMEPAGE=https://www.freedesktop.org/wiki/Software/dbus/
LICENSE="afl-2.1 OR gnu-gpl-v2"
CATEGORIES=sysutils
VERSION=1.16.6
PKGREVISION=3
URL=https://dbus.freedesktop.org/releases/dbus/dbus-$VERSION.tar.xz
MESON_OPTS="-Dmessage_bus=true -Dtools=true -Dmodular_tests=disabled
 -Dsystemd=disabled -Dx11_autolaunch=disabled -Dselinux=disabled
 -Dapparmor=disabled -Dlibaudit=disabled -Dlaunchd=disabled
 -Dkqueue=disabled -Dinotify=disabled -Depoll=disabled
 -Ddoxygen_docs=disabled -Dxml_docs=disabled -Dducktype_docs=disabled
 -Dqt_help=disabled -Dasserts=false -Dchecks=false -Dstats=false
 -Duser_session=false"

# What only a system bus needs (its set-user-ID helper), examples and tests
# are left out.
port_install() {
	DESTDIR="$DESTDIR" meson install -C "$BUILD/obj"
	rm -rf "$DESTDIR$PREFIX/libexec/dbus-daemon-launch-helper" \
	    "$DESTDIR$PREFIX/bin/dbus-test-tool" "$DESTDIR$PREFIX/share/doc/dbus" \
	    "$DESTDIR$PREFIX/etc/dbus-1/system.conf" "$DESTDIR$PREFIX/share/dbus-1/system.conf"
}
