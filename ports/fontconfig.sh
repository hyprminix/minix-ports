# fontconfig: font discovery (cairo, Weston clients).  Fonts are looked up
# in /usr/pkg/share/fonts; configuration in /usr/pkg/etc/fonts.
COMMENT="Library for configuring and finding fonts"
HOMEPAGE=https://www.freedesktop.org/wiki/Software/fontconfig/
LICENSE=mit
CATEGORIES=fonts
DEPENDS=dejavu-fonts
VERSION=2.19.0
URL=https://gitlab.freedesktop.org/api/v4/projects/890/packages/generic/fontconfig/$VERSION/fontconfig-$VERSION.tar.xz
MESON_OPTS="-Ddoc=disabled -Dnls=disabled -Dtests=disabled -Dtools=enabled -Dcache-build=disabled -Diconv=disabled -Ddefault-fonts-dirs=/usr/pkg/share/fonts"
