# refuse.sh URL OLD NEW: in the guest: upgrades that must not begin, and what may
# happen between the beginning and the restart
U=$1 OLD=$2 NEW=$3 C=/usr/pkg/etc/mpkg.conf S=/usr/pkg/var/db/mpkg/system D=/usr/pkg/var/cache/mpkg/system; fails=0
ok() { echo "SYSTEM: ok   $*"; }
bad() { echo "SYSTEM: FAIL $*"; fails=$((fails + 1)); head -c 600 /tmp/o; }
from() { echo "system = $U/$1" > $C; }
refuse() {	# <what> <text>
	if mpkg -y system upgrade > /tmp/o 2>&1; then bad "$1: went on"; return; fi
	grep -q "$2" /tmp/o && [ ! -e $S/state ] && [ ! -e /etc/rc.d/mpkg_system ] && ok "$1: refused" || bad "$1"
}
until ftp -Vo /root/snap.sh $U/snap.sh > /dev/null 2>&1; do sleep 1; done; ftp -Vo /root/cmp.sh $U/cmp.sh
sh /root/snap.sh /root/before > /dev/null
from f-sig; refuse "a wrong signature" "does not match a trusted key"
from f-unsigned; refuse "no signature" "Not Found"
from f-id; refuse "another distribution's" "is for otheros"
from f-since; refuse "too old for it" "only from $NEW"
from f-index; refuse "a changed list of files" "checksum mismatch"
from f-data; refuse "a changed archive" "checksum mismatch"
from nowhere; refuse "no such place" "Not Found"
from small; (echo n) | mpkg system upgrade > /tmp/o 2>&1 && bad "no: went on" || { [ ! -e $S/state ] && ok "answer no: nothing done" || bad "answer no"; }
from f-same; mpkg -y system upgrade > /tmp/o 2>&1 && grep -q "is the newest" /tmp/o && ok "the same version: nothing to do" || bad "same version"
from f-old; mpkg -y system upgrade > /tmp/o 2>&1 && grep -q "is the newest" /tmp/o && ok "an older version: nothing to do" || bad "older version"
mpkg -y system undo > /tmp/o 2>&1 && bad "undo without an upgrade" || ok "undo without an upgrade: refused"
# without much room
from small; n=$(df -k /usr | awk 'NR == 2 { print int($4 / 1024) - 60 }')
dd if=/dev/zero of=/usr/full bs=1048576 count=$n 2> /dev/null; refuse "a full /usr" "not enough disk space in /usr"; rm -f /usr/full
n=$(df -k / | awk 'NR == 2 { print int($4 / 1024) - 15 }'); dd if=/dev/zero of=/full bs=1048576 count=$n 2> /dev/null; refuse "a full /" "not enough disk space in /:"; rm -f /full
# a user other than root
useradd -m sutest > /dev/null 2>&1; su -l sutest -c "PATH=\$PATH:/usr/pkg/bin; mpkg system check; mpkg system upgrade" < /dev/null > /tmp/o 2>&1
grep -q "$OLD -> $NEW" /tmp/o && [ ! -e $S/state ] && ok "without root: check works, upgrade does not" || bad "without root"
userdel -r sutest > /dev/null 2>&1; rm -f /etc/usermgmt.conf
sh /root/snap.sh /root/now > /dev/null; sh /root/cmp.sh /root/before /root/now > /tmp/o; grep -q SAME /tmp/o && ok "the system is as it was" || bad "changed:"
# killed on the way
mpkg -y system upgrade > /tmp/o 2>&1 & until [ -e $S/state ]; do sleep 0.1; done; sleep 1
kill -9 $(ps -axo pid,comm | awk '$2 == "mpkg" { print $1 }'); wait 2> /dev/null
mpkg -y install zlib > /tmp/o 2>&1 && bad "install meanwhile" || { grep -q 'was interrupted' /tmp/o && ok "killed: other work has to wait" || bad "install meanwhile"; }
mpkg system | grep -q 'was interrupted' && ok "it says so" || bad "status"
mpkg -y system upgrade > /tmp/o 2>&1 && grep -q 'finishing it' /tmp/o && mpkg system | grep -q 'restart the computer' && ok "the next upgrade finishes it" || bad "finishing"
mpkg -y system upgrade > /tmp/o 2>&1 && bad "twice" || ok "a second one has to wait for the restart"
# going back before the restart, killed too
mpkg -y system undo > /tmp/o 2>&1 & until grep -q undoing $S/state; do sleep 0.05; done; sleep 0.3
kill -9 $(ps -axo pid,comm | awk '$2 == "mpkg" { print $1 }'); wait 2> /dev/null
mpkg -y system undo > /tmp/o 2>&1 || bad "undo"; [ ! -e $S ] && [ ! -e /etc/rc.d/mpkg_system ] && ok "undo before the restart" || bad "undo left something"
sh /root/snap.sh /root/now > /dev/null; sh /root/cmp.sh /root/before /root/now > /tmp/o; grep -q SAME /tmp/o && ok "the system is as it was" || bad "changed:"
grep -q 'Go back' /boot.cfg && bad "still in the menu" || ok "nothing in the menu"
# again, then keep it
rm -rf /etc/boot.cfg.local; echo 'menu=Mine:prompt' > /etc/boot.cfg.local
mpkg -y system upgrade > /tmp/o 2>&1 || bad "upgrade after undo"
mpkg -y system keep > /tmp/o 2>&1 && bad "keep before the restart" || ok "keep has to wait for the restart"
grep -Ec 'menu=(Mine|Go back)' /boot.cfg | grep -q 2 && ok "my own menu entry stays" || bad "menu"
[ $fails = 0 ] && echo "SYSTEM: refusals passed" || echo "SYSTEM: FAIL $fails"
