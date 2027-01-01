#!/bin/sh
# test-mpkg.sh - mpkg gate (Phase 17): the mpkg client in a clean MINIX
# against test repositories served over HTTP from the host
# (tests/mpkg/mkrepos.py, tests/mpkg/server.py, one of them redirecting
# like GitHub Releases), with QEMU user networking (host = 10.0.2.2).
# Needs the packages (pkg/mkpkgs.py, with mpkg) and the signing key
# (pkg/signrepo.sh).  IMAGE=<path> and PKGS=<dir> override the image and the
# packages.  amd64 only.
# At the same time, in guests of their own: interrupted upgrades
# (tests/mpkg/interrupt.sh), stopped at INTERRUPTS (default 40) points.
# UNPUBLISHED=1: the repository for this OS release is not on GitHub yet.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
REPO="$HERE/../minix"
PKGS=${PKGS:-"$HERE/build/amd64/packages/All"}
WORK="$HERE/build/amd64/test-mpkg"
LOG="$HERE/tests/last-mpkg-amd64.log"
rm -rf "$WORK"
mkdir -p "$WORK/payload/scripts"
python3 "$HERE/tests/mpkg/mkrepos.py" "$PKGS" "$WORK/repos"
cp "$HERE/tests/mpkg/mpkg.sh" "$WORK/payload/scripts/"
python3 "$HERE/tests/mpkg/server.py" "$WORK/repos" "$WORK/port" 2> "$WORK/server.log" &
SERVER=$!
trap 'kill $SERVER 2>/dev/null' EXIT
i=0; while [ ! -f "$WORK/port" ] && [ $i -lt 50 ]; do sleep 0.1; i=$((i + 1)); done
PORT=$(cat "$WORK/port")
OSREL=$(sh "$REPO/sys/conf/osrelease.sh")
# The version of a port's package: <VERSION>[nb<PKGREVISION>]
pkgv() {
	sed -n -e 's/^VERSION=//p' -e 's/^PKGREVISION=/nb/p' "$HERE/ports/$1.sh" | tr -d '\n'
}
MPKGV=$(pkgv mpkg)
ZLIBV=$(pkgv zlib)
GITV=$(pkgv git)
LAZYGITV=$(pkgv lazygit)
# as tests/mpkg/mkrepos.py names it
_r=${ZLIBV##*nb}; [ "$_r" = "$ZLIBV" ] && _r=0
ZLIBNEXT=${ZLIBV%nb*}nb$((_r + 1))
# interrupt.sh ARGS: log in tests/last-mpkg-interrupt-<first arg>.log
mkdir "$WORK/interrupt"
cp -r "$WORK/repos/one" "$WORK/repos/two" "$HERE/tests/mpkg/interrupt.sh" "$WORK/interrupt/"
interrupt() {
	l="$HERE/tests/last-mpkg-interrupt-$1.log"; shift
	"$REPO/releasetools/x86_qemu.py" --arch amd64 ${IMAGE:+--image "$IMAGE"} \
		--payload "$WORK/interrupt" --timeout 900 --mem ${MEM:-1024} \
		--cmd "sh /mnt/interrupt.sh /mnt $*" --expect INTERRUPT-OK --log "$l" > /dev/null
}
N=${INTERRUPTS:-40}
interrupt a "$N" 1 $((N / 2)) & A=$!
interrupt b "$N" $((N / 2 + 1)) "$N" & B=$!
interrupt c "$N" 1 0 & C=$!
"$REPO/releasetools/x86_qemu.py" --arch amd64 ${IMAGE:+--image "$IMAGE"} --net \
	--payload "$WORK/payload" --timeout 900 --mem ${MEM:-1024} \
	--cmd "ZLIBV=$ZLIBV ZLIBNEXT=$ZLIBNEXT GITV=$GITV LAZYGITV=$LAZYGITV sh /mnt/scripts/mpkg.sh http://10.0.2.2:$PORT $OSREL $MPKGV ${UNPUBLISHED:+1}" \
	--expect 'MPKG-OK' \
	--log "$LOG" > /dev/null || rc=$?
grep -a '^MPKG\|^  \|packages* (' "$LOG" | tr -d '\r'
for i in a b c; do
	case $i in a) p=$A ;; b) p=$B ;; c) p=$C ;; esac
	wait $p || rc=$?
	grep -a '^INTERRUPT' "$HERE/tests/last-mpkg-interrupt-$i.log" | tr -d '\r'
done
exit ${rc:-0}
