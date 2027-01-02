# cmp.sh A B: what differs between two snapshots, without what always does
f() { grep -v -e '/etc/\(master\.\)*passwd$' -e '/etc/group$' -e '/etc/s*pwd\.db$' -e '/usr/adm/' -e 'byfile\.db$' -e 'REQUIRED_BY$' -e '\.lease$' -e '/var/db/dhcpcd' \
	-e '/var/db/entropy' -e '/boot/minix/[0-9]' -e '/lost+found' -e 'whatis\.db' -e '/etc/hostid' -e '/etc/resolv\.conf$' -e '/usr/pkg/etc/mpkg\.conf$' -e '/var/cron' -e '/etc/saved$' -e ' /boot\.cfg$' -e '/usr/pkg/share/mpkg-test/[^/]*$' -e '^dir /usr/pkg' $1; }
f $1 > /tmp/1; f $2 > /tmp/2
if cmp -s /tmp/1 /tmp/2; then echo "SAME as $1"; else echo "DIFFERENT from $1"; diff /tmp/1 /tmp/2 | grep '^[<>]' | head -12; fi
