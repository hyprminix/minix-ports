#!/bin/sh
# test-system.sh OLD_IMAGE - gate for "mpkg system upgrade": an installed
# older release (its disk image, with a boot loader and mpkg) is upgraded to
# the present OS build, in guests that start as a computer does.
#
#   MINIX_SETS=<dir>  sets to upgrade to (../obj.docker.amd64/releasedir/...)
#   NEW=<version>     their OS release (default: that of ../minix)
#   CUTS=<n>          power cuts at n moments (default 24)
#
# The build gets made-up changes of every kind (tests/system/mock.py), once
# few and once in nearly every program.  Checked, by comparing all files of
# the system: the upgrade and its packages; going back from the boot menu;
# power cuts while files are replaced, while packages are, and while going
# back, some of them twice; and what must be refused (wrong signatures,
# damaged files, full disks ...).  About ten minutes, 8 GB of memory and
# 10 GB of disk space.  The user's key signs the test packages only.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
[ $# = 1 ] || { sed -n '2,/^set/p' "$0" | sed '$d;s/^# *//'; exit 2; }
NEW=${NEW:-$(sh "$HERE/../minix/sys/conf/osrelease.sh")}
exec python3 "$HERE/tests/system/gate.py" "$1" \
    "${MINIX_SETS:-$HERE/../obj.docker.amd64/releasedir/amd64/binary/sets}" "$NEW" \
    "$HERE/build/amd64/test-system"
