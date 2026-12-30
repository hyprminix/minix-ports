# harfbuzz: text shaping for pango and WebKit.  The freetype and ICU
# (harfbuzz-icu, needed by WebKit) integrations are enabled; alternate
# shapers, utilities, and developer extras are omitted.
COMMENT="OpenType text shaping engine"
HOMEPAGE=https://harfbuzz.github.io/
LICENSE=mit
CATEGORIES="fonts textproc"
VERSION=15.2.0
URL=https://github.com/harfbuzz/harfbuzz/releases/download/$VERSION/harfbuzz-$VERSION.tar.xz
MESON_OPTS="-Dglib=disabled -Dgobject=disabled -Dcairo=disabled -Dchafa=disabled -Dicu=enabled -Dgraphite=disabled -Dgraphite2=disabled -Dfreetype=enabled -Dgdi=disabled -Ddirectwrite=disabled -Dcoretext=disabled -Dwasm=disabled -Dtests=disabled -Dintrospection=disabled -Ddocs=disabled -Ddoc_tests=false -Dutilities=disabled -Draster=disabled -Dvector=disabled -Dgpu=disabled -Dgpu_demo=disabled -Dbenchmark=disabled -Dragel_subproject=false"
