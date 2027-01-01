#!/bin/sh
# mpkg.sh BASEURL OS_RELEASE MPKG_VERSION - in-guest part of test-mpkg.sh (Phase 17): mpkg against
# the host's test repositories (tests/mpkg/mkrepos.py) over HTTP, $1/gh
# answering with a redirect as GitHub Releases do.  Bootstrap with the base
# system's pkg_add, then mpkg update/search/info/install/list/upgrade/
# remove/autoremove; a broken signature and a swapped package refused; a
# full disk refused; no downloads left.  With a fourth argument the default
# repository need not be there yet.  ZLIBV, GITV, LAZYGITV: the
# versions of these packages, ZLIBNEXT: zlib's in the repository "next".
B=$1 V=$2 MV=$3 UNPUBLISHED=$4
PATH=/sbin:/usr/sbin:/bin:/usr/bin:/usr/pkg/sbin:/usr/pkg/bin; export PATH
fails=0
ok() { echo "MPKG: ok   $*"; }
bad() { echo "MPKG: FAIL $*"; fails=$((fails + 1)); }
has() { grep -q -- "$1" /tmp/out; }
npkgs() { pkg_info 2>/dev/null | wc -l | tr -d ' '; }

dhcpcd -qM -4 -w em0 > /dev/null 2>&1 && ok "network (DHCP on em0)" || bad "dhcp"

# The image: MINIX $V with mpkg preinstalled (releasetools
# PREINSTALL_PACKAGES), registered in pkg_install's database.
[ "$(uname -r)" = "$V" ] && ok "uname -r: $V" || bad "uname -r: $(uname -r), not $V"
[ "$(pkg_info -e mpkg)" = "mpkg-$MV" ] && pkg_admin check mpkg > /dev/null 2>&1 &&
    ok "preinstalled: mpkg-$MV, pkg_admin check" || bad "preinstalled mpkg: $(pkg_info -e mpkg)"
[ "$(mpkg version 2>&1)" = "mpkg ${MV%nb*}" ] && ok "mpkg ${MV%nb*} runs" || bad "mpkg version: $(mpkg version 2>&1)"
# Default repository: the GitHub release for this release (uname -r).
mpkg update > /tmp/out 2>&1
has "from https://github.com/hyprminix/minix-ports/releases/download/packages-minix-$V-amd64\$" &&
    ok "default repository: packages-minix-$V-amd64" || { bad "default repository:"; cat /tmp/out; }
if has "packages, signed by key"; then
	ok "it is there: $(grep signed /tmp/out)"
elif [ -n "$UNPUBLISHED" ]; then
	echo "MPKG: skip it is not there yet: $(tail -1 /tmp/out)"
else
	bad "it is not there:"; cat /tmp/out
fi

# Bootstrap (images without mpkg): the base pkg_add over http, through
# the redirect, by full URL (GitHub Releases have no directory listing
# for PKG_PATH patterns).
pkg_delete mpkg > /tmp/out 2>&1 && [ ! -e /usr/pkg/bin/mpkg ] && ok "pkg_delete the preinstalled mpkg" ||
    { bad "pkg_delete mpkg:"; cat /tmp/out; }
if pkg_add $B/gh/mpkg-$MV.tgz > /tmp/out 2>&1; then
	ok "bootstrap: pkg_add $B/gh/mpkg-$MV.tgz"
else
	bad "bootstrap pkg_add:"; cat /tmp/out
fi
v=$(mpkg version 2>&1)
[ "$v" = "mpkg ${MV%nb*}" ] && ok "$v runs" || bad "mpkg version: $v"

export MPKG_REPO=$B/gh
mpkg update > /tmp/out 2>&1 && has "packages, signed by key b18989747edb566b" &&
    ok "update: $(grep signed /tmp/out)" || { bad "update:"; cat /tmp/out; }
mpkg search terminal git > /tmp/out 2>&1 && has "lazygit-0.68.0" &&
    ok "search: $(cat /tmp/out)" || { bad "search:"; cat /tmp/out; }
mpkg info lazygit > /tmp/out 2>&1 && has "Depends on:  git>=$GITV" && has "Installed:   no" &&
    ok "info lazygit" || { bad "info:"; cat /tmp/out; }

# A repository whose signature does not match: refused, nothing kept.
MPKG_REPO=$B/bad mpkg update > /tmp/out 2>&1 && bad "bad signature accepted" ||
    { has "does not match a trusted key" && ok "bad signature refused" || { bad "bad repo:"; cat /tmp/out; }; }
# A package file that is not the signed one: refused before installing.
MPKG_REPO=$B/evil mpkg -y install lazygit > /tmp/out 2>&1 && bad "swapped package accepted" ||
    { has "checksum mismatch" && ok "swapped package refused" || { bad "evil repo:"; cat /tmp/out; }; }
[ "$(npkgs)" = 1 ] && ok "nothing installed from it" || bad "$(npkgs) packages after the evil repo"

# A repository that fails the first request for each file (503): tried again.
MPKG_REPO=$B/flaky mpkg -y install zlib > /tmp/out 2>&1 && has "trying again" && pkg_info -qe zlib &&
    ok "failed downloads tried again: $(grep -c 'trying again' /tmp/out) times" ||
    { bad "flaky repository:"; cat /tmp/out; }
mpkg -y remove zlib > /dev/null 2>&1

# A disk with too little space left: refused, nothing changed; downloads of
# other packages are deleted before the space is looked at.
cached() { ls /usr/pkg/var/cache/mpkg | wc -l | tr -d ' '; }
echo old > /usr/pkg/var/cache/mpkg/old-1.0.tgz
had=$(npkgs)
free=$(df -kP /usr | awk 'NR == 2 { print $4 }')
dd if=/dev/zero of=/usr/fill bs=1024k count=$((free / 1024 - 20)) 2> /dev/null
mpkg -y install lazygit > /tmp/out 2>&1 && bad "installed on a full disk" ||
    { has "not enough disk space" && ok "full disk: $(grep needed /tmp/out)" || { bad "full disk:"; cat /tmp/out; }; }
[ "$(npkgs)" = "$had" ] && [ "$(cached)" = 0 ] && ok "nothing installed, old downloads deleted" ||
    bad "after the full disk: $(npkgs) packages (had $had), $(cached) downloads"
rm -f /usr/fill

# A good download from an earlier try is used: this repository has only the
# index, not the packages.
mkdir -p /tmp/idx
for f in pkg_summary.gz pkg_summary.gz.sig; do ftp -V -o /tmp/idx/$f $B/good/$f > /dev/null 2>&1; done
ftp -V -o /usr/pkg/var/cache/mpkg/zlib-$ZLIBV.tgz $B/good/zlib-$ZLIBV.tgz > /dev/null 2>&1
MPKG_REPO=/tmp/idx mpkg -y install zlib > /tmp/out 2>&1 && pkg_info -qe zlib && [ "$(cached)" = 0 ] &&
    ok "an earlier download is used" || { bad "earlier download:"; cat /tmp/out; }
mpkg -y remove zlib > /dev/null 2>&1

mpkg -y install lazygit > /tmp/out 2>&1 && ok "install lazygit" || { bad "install:"; cat /tmp/out; }
grep -E "^  |packages? \(" /tmp/out
for p in lazygit git openssl zlib gcc-runtime; do
	pkg_info -qe $p || bad "$p not installed"
done
lazygit --version | grep -q "version=${LAZYGITV%nb*}" && ok "lazygit runs" || bad "lazygit does not run"
mpkg list > /tmp/out 2>&1
has "^\*git-$GITV" && has "^ lazygit-$LAZYGITV" && has "^ mpkg-$MV" &&
    ok "list: dependencies marked" || { bad "list:"; cat /tmp/out; }
mpkg -y install lazygit > /tmp/out 2>&1 && has "is installed" && ok "install again: already installed" ||
    { bad "install again:"; cat /tmp/out; }

# Without root: look for upgrades, with a package list of the user's own.
mkdir -p /tmp/u && chown nobody /tmp/u
user() { su -m nobody -c "HOME=/tmp/u MPKG_REPO=$1 mpkg $2" > /tmp/out 2>&1; }
user $B/gh check && has "Everything is up to date" && ok "check as a user: up to date" ||
    { bad "check:"; cat /tmp/out; }
user $B/next check && [ "$(cat /tmp/out)" = "zlib $ZLIBV -> $ZLIBNEXT" ] && ok "check: $(cat /tmp/out)" ||
    { bad "check finds the upgrade:"; cat /tmp/out; }
user $B/next table && awk -F'\t' -v n=$ZLIBNEXT -v v=$ZLIBV '
	NF != 7 { bad = 1 }
	$1 == "zlib" && $2 == "U" && $3 == n && $4 == v && $6 ~ /git/ { z = 1 }
	$1 == "lazygit" && $2 == "i" && $6 == "" { l = 1 }
	$1 == "fontconfig" && $2 == "-" && $4 == "" { m = 1 }
	END { exit bad || !(z && l && m) }' /tmp/out && ok "table: $(wc -l < /tmp/out | tr -d ' ') packages" ||
    { bad "table:"; head -20 /tmp/out; }
mpkg table 2> /tmp/err | head -1 > /tmp/out; has "^ca-certificates" && [ ! -s /tmp/err ] &&
    ok "table | head: no complaint" || { bad "table | head:"; cat /tmp/out /tmp/err; }
user $B/bad check && bad "check: bad signature accepted" ||
    { has "does not match a trusted key" && ok "check: bad signature refused" || { bad "check, bad repo:"; cat /tmp/out; }; }
[ "$(pkg_info -e zlib)" = zlib-$ZLIBV ] && ok "check changed nothing" || bad "zlib after check: $(pkg_info -e zlib)"

# Upgrade: the next repository has zlib-$ZLIBNEXT.
MPKG_REPO=$B/next mpkg -y upgrade > /tmp/out 2>&1 && ok "upgrade" || { bad "upgrade:"; cat /tmp/out; }
grep "^  " /tmp/out
[ "$(cached)" = 0 ] && ok "no downloads left after install and upgrade" || bad "$(cached) downloads left"
[ "$(pkg_info -e zlib)" = zlib-$ZLIBNEXT ] && ok "zlib is now $(pkg_info -e zlib)" || bad "zlib: $(pkg_info -e zlib)"
rm -rf /tmp/r && mkdir /tmp/r && cd /tmp/r && git init -q && echo x > x && git add x &&
    git -c user.name=t -c user.email=t@t commit -qm x && ok "git works after the upgrade" || bad "git after upgrade"
cd /
MPKG_REPO=$B/next mpkg -y upgrade > /tmp/out 2>&1 && has "Nothing to do" && ok "upgrade again: nothing to do" ||
    { bad "upgrade again:"; cat /tmp/out; }

# Removing.
mpkg -y remove git > /tmp/out 2>&1 && bad "removed git that lazygit needs" ||
    { has "needed by lazygit" && ok "remove git refused: needed by lazygit" || { bad "remove git:"; cat /tmp/out; }; }
mpkg -y remove lazygit > /tmp/out 2>&1 && has "no longer needed" && ok "remove lazygit: $(grep 'no longer' /tmp/out)" ||
    { bad "remove lazygit:"; cat /tmp/out; }
mpkg -y autoremove > /tmp/out 2>&1 && ok "autoremove" || { bad "autoremove:"; cat /tmp/out; }
[ "$(pkg_info -e mpkg)" = mpkg-$MV ] && [ "$(npkgs)" = 1 ] && ok "only mpkg is left" ||
    { bad "left:"; pkg_info; }
[ ! -e /usr/pkg/bin/git ] && [ ! -e /usr/pkg/bin/lazygit ] && ok "their files are gone" || bad "files left"
# Install scripts: caches made on install, gone on removal.
mpkg -y install fontconfig shared-mime-info > /tmp/out 2>&1 && ok "install fontconfig shared-mime-info" ||
    { bad "install fontconfig shared-mime-info:"; cat /tmp/out; }
[ -d /usr/pkg/var/cache/fontconfig ] && fc-list : family | grep -qx 'DejaVu Sans' &&
    ok "font cache made; fc-list: DejaVu Sans" || bad "font cache: $(fc-list : family 2>&1 | head -3)"
[ -f /usr/pkg/share/mime/mime.cache ] && grep -q '^text/html$' /usr/pkg/share/mime/types &&
    ok "MIME database made on the guest" || bad "MIME database: $(ls /usr/pkg/share/mime 2>&1 | head -5)"
mpkg -y remove fontconfig shared-mime-info > /tmp/out 2>&1 && mpkg -y autoremove >> /tmp/out 2>&1 &&
    ok "remove + autoremove" || { bad "remove fontconfig shared-mime-info:"; cat /tmp/out; }
n=$(find /usr/pkg/var/cache/fontconfig /usr/pkg/share/mime /usr/pkg/share/fonts -type f 2>/dev/null | wc -l | tr -d ' ')
[ "$n" = 0 ] && ok "no cache or database file left" || bad "$n files left: $(find /usr/pkg/var/cache/fontconfig /usr/pkg/share/mime -type f | head -3)"
[ "$(pkg_info -e mpkg)" = mpkg-$MV ] && [ "$(npkgs)" = 1 ] && ok "only mpkg is left again" ||
    { bad "left:"; pkg_info; }
mpkg clean > /tmp/out 2>&1 && ok "$(cat /tmp/out)" || bad "clean"

if [ $fails = 0 ]; then echo MPKG-OK; else echo "MPKG: $fails failed"; fi
