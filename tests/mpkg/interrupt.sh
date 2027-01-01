#!/bin/sh
# interrupt.sh DIR N [FROM [TO]] - in-guest part of test-mpkg.sh: interrupted
# upgrades.  DIR has the repositories "one" and "two" (tests/mpkg/mkrepos.py),
# which differ in every package, mpkg's own too.  Upgrades from one to two,
# killed after FROM..TO of N equal parts of the time it takes, are finished by
# the boot script, "mpkg repair" or the next "mpkg upgrade"; every third
# repair is killed once as well.  Every file and database entry has to be the
# same as after an upgrade that was left alone.  TO=0: only the other cases:
# two mpkg at once, lost downloads, giving up, a pkg_add that fails.
D=$1 N=$2 FROM=${3:-1} TO=${4:-$2}
PATH=/sbin:/usr/sbin:/bin:/usr/bin:/usr/pkg/sbin:/usr/pkg/bin; export PATH
P=/usr/pkg DB=/usr/pkg/var/db/pkg S=/usr/pkg/var/db/mpkg
fails=0
ok() { echo "INTERRUPT: ok   $*"; }
bad() { echo "INTERRUPT: FAIL $*"; fails=$((fails + 1)); }
# caches and the file index are not compared byte for byte
state() {
	(cd $P && find . -type f ! -path './var/db/*' ! -path './var/cache/*' | sort | xargs cksum
	find . -type l ! -path './var/*' | sort | while read l; do echo "$l -> $(readlink $l)"; done
	cd $DB && for p in *-*; do
		echo "$p: $(ls $p | tr '\n' ' ')"; cksum $p/+CONTENTS
		sort $p/+REQUIRED_BY 2> /dev/null; cat $p/+INSTALLED_INFO 2> /dev/null
	done) > $1
	pkg_admin check > /tmp/check 2>&1 || tail -3 /tmp/check >> $1
	for p in $(ls $DB | grep -e -); do
		f=$(grep -v '^@' $DB/$p/+CONTENTS | head -1)
		[ "$(pkg_info -Fe $P/$f 2> /dev/null)" = "$p" ] || echo "index: $f is not of $p" >> $1
	done
}
stop() { for p in $(ps -axo pid,command | awk '$2 ~ /(^|\/)(mpkg|pkg_add|pkg_delete|pkg_admin)$/ { print $1 }'); do kill -9 $p 2> /dev/null; done; }
now() { date +%s; }

rm -f /etc/rc.d/mpkg; rm -rf "${S:?}"
pkg_delete mpkg > /dev/null 2>&1
pkg_add $D/one/mpkg-*.tgz && MPKG_REPO=$D/one mpkg -y -q install lazygit fontconfig shared-mime-info > /tmp/out 2>&1 &&
    ok "installed: $(ls $DB | grep -c -e -) packages" || { bad "install:"; tail /tmp/out; }
[ ! -e /etc/rc.d/mpkg ] && [ ! -e $S/journal ] && ok "nothing left of it" || bad "left: $(ls $S)"
(cd $P && tar cf /usr/one.tar .)
export MPKG_REPO=$D/two
mpkg -y -q upgrade > /tmp/out 2>&1 || { bad "upgrade:"; tail /tmp/out; }
# The first one reads everything from the disk; the time of one like those below.
rm -rf "${P:?}"/*; (cd $P && tar xpf /usr/one.tar); hash -r
t=$(now); mpkg -y -q upgrade > /tmp/out 2>&1 || { bad "upgrade:"; tail /tmp/out; }
t=$(($(now) - t)); ok "upgrade: $t seconds"
state /tmp/want
grep '^index' /tmp/want > /tmp/x && { bad "file index:"; head -3 /tmp/x; }

n=$FROM hit=0 cache=/usr/pkg/var/cache/mpkg
while [ $n -le $TO ]; do
	rm -rf "${P:?}"/*; rm -f /etc/rc.d/mpkg; (cd $P && tar xpf /usr/one.tar); hash -r
	mpkg -y -q upgrade > /tmp/out 2>&1 &
	sleep $(awk "BEGIN { printf \"%.3f\", $n * ($t + 0.5) / $N }"); stop; wait 2> /dev/null
	at="at $n/$N, "
	# mpkg was killed just when it had started one
	left=$(ps -axo stat,comm | grep pkg_ | tr '\n' ' '); [ -z "$left" ] || at="${at}left running: $left, "
	# after the last package its download may stay, until the next install
	[ -f $S/journal ] || rm -f $cache/*
	if [ -f $S/journal ]; then
		hit=$((hit + 1)); at="$at$(sed -n '2p;3p' $S/journal | cut -d ' ' -f 1 | tr '\n' ' '), "
		[ -x /etc/rc.d/mpkg ] || bad "$at: no boot script"
		if [ $((n % 3)) = 0 ]; then
			sh /etc/rc.d/mpkg faststart > /tmp/out 2>&1 &
			sleep 0.$((n % 7 + 2)); stop; wait 2> /dev/null; at="${at}twice, "
		fi
	fi
	if [ -x /etc/rc.d/mpkg ] && [ $((n % 2)) = 0 ]; then how="boot script"; sh /etc/rc.d/mpkg faststart > /tmp/out 2>&1
	elif [ -x $P/bin/mpkg ]; then how="upgrade"
	else how="saved mpkg"; $S/mpkg repair > /tmp/out 2>&1; fi
	hash -r; mpkg -y -q upgrade >> /tmp/out 2>&1; r=$?
	# mpkg itself was written in part: what README.md says to do then
	if [ $r -ge 126 ] && [ -f $S/journal ]; then
		how="$how, saved mpkg"; $S/mpkg repair >> /tmp/out 2>&1; hash -r; mpkg -y -q upgrade >> /tmp/out 2>&1; r=$?
	fi
	state /tmp/got
	if [ $r = 0 ] && cmp -s /tmp/want /tmp/got && [ ! -e /etc/rc.d/mpkg ] && [ ! -e $S/journal ] &&
	    [ "$(ls $cache | wc -l | tr -d ' ')" = 0 ]; then ok "$at$how"
	else bad "$at$how (rc $r)"; tail -5 /tmp/out; diff /tmp/want /tmp/got | head -8; ls $S; fi
	n=$((n + 1))
done
if [ $TO != 0 ]; then [ $hit -gt $(((TO - FROM) / 8)) ] && ok "$hit of $((TO - FROM + 1)) hit unfinished work" || bad "only $hit hit unfinished work"; fi

# begin [NAME]: stopped while it is at NAME, or git, the biggest one.
begin() {
	rm -rf "${P:?}"/*; rm -f /etc/rc.d/mpkg; (cd $P && tar xpf /usr/one.tar); hash -r
	mpkg -y -q upgrade > /tmp/out 2>&1 &
	i=0; while [ $i -lt 400 ] && ! { [ "$(sed -n 2p $S/journal 2> /dev/null)" = started ] &&
	    sed -n 3p $S/journal | grep -q "^${1:-git}-"; }; do sleep 0.02; i=$((i + 1)); done
}
# hit NAME: stopped while NAME was being unpacked; not always at the first try.
hit() {
	t=0
	while begin $1; stop; wait 2> /dev/null; while ps -axo comm | grep -q pkg_; do sleep 0.1; done
	    ! { [ "$(sed -n 2p $S/journal 2> /dev/null)" = started ] && sed -n 3p $S/journal | grep -q "^$1-"; }; do
		t=$((t + 1)); [ $t -lt 10 ] || { bad "never stopped at $1"; return 1; }
	done
}
same() { state /tmp/got; cmp -s /tmp/want /tmp/got && ok "$1" || { bad "$1"; diff /tmp/want /tmp/got | head -8; }; }
says() { grep -q "$1" /tmp/o2; }
if [ $TO = 0 ]; then
	begin; mpkg -y upgrade > /tmp/o2 2>&1 && bad "two at once" || { says "another mpkg is at work" && ok "a second mpkg is refused" || { bad "second mpkg:"; cat /tmp/o2; }; }
	for p in $(ps -axo pid,command | awk '$2 ~ /(^|\/)mpkg$/ { print $1 }'); do kill -9 $p; done
	mpkg -y repair > /tmp/o2 2>&1; says "waiting for pkg_add" && ok "waits for a left over pkg_add" || echo "INTERRUPT: skip pkg_add was done already: $(tail -1 /tmp/o2)"
	wait 2> /dev/null; same "then it is finished"

	hit git
	mpkg list > /tmp/o2 2>&1; says 'was interrupted: "mpkg repair"' && ok "list tells" || { bad "list:"; head -3 /tmp/o2; }
	mpkg clean > /tmp/o2 2>&1 && bad "clean" || { says "needs its downloads" && ok "clean refused" || { bad "clean:"; cat /tmp/o2; }; }
	set -- $(sed -n '3,$p' $S/journal | grep -v end | cut -d ' ' -f 2)
	rm $P/var/cache/mpkg/$1; echo damaged > $P/var/cache/mpkg/$2
	mpkg repair > /tmp/o2 2>&1 && says "Fetching $1" && says "Fetching $2" && same "lost and damaged downloads fetched again: $1 $2" || { bad "repair:"; cat /tmp/o2; }
	mpkg repair > /tmp/o2 2>&1 && says "Nothing to repair" && ok "nothing to repair" || bad "repair again"

	hit git
	mpkg repair --drop > /tmp/o2 2>&1 && ! pkg_info -qe git && [ ! -e $S/journal ] && [ ! -e /etc/rc.d/mpkg ] && pkg_admin check > /dev/null 2>&1 &&
	    ok "given up: $(cat /tmp/o2)" || { bad "drop:"; cat /tmp/o2; ls $S; }
	mpkg -y -q upgrade > /tmp/o2 2>&1 && pkg_info -qe git && git --version > /dev/null && ok "upgrade brings it back" || { bad "after drop:"; cat /tmp/o2; }

	# What a power cut can leave after fsck: a file as the old database
	# entry, a file as a directory, two names for one file.
	hit git
	old=$(sed -n 3p $S/journal | cut -d ' ' -f 5)
	rm -rf "${DB:?}/${old:?}" $P/share/mpkg-test/git $P/bin/git-shell $P/bin/scalar
	for f in "$DB/$old" $P/share/mpkg-test/git $P/bin/git-shell; do echo wrong > $f; done
	ln $P/bin/git-shell $P/bin/scalar
	mpkg repair > /tmp/o2 2>&1 && same "names that lead to the wrong thing" || { bad "wrong names:"; cat /tmp/o2; }

	# mpkg itself in part, and how the boot script deals with that
	for how in "$S/mpkg repair" "sh /etc/rc.d/mpkg faststart"; do
		hit mpkg
		dd if=$S/mpkg of=$P/bin/mpkg bs=1024 count=378 2> /dev/null; chmod 755 $P/bin/mpkg
		$how > /tmp/o2 2>&1 && same "half an mpkg: $how" || { bad "half an mpkg:"; cat /tmp/o2; }
	done

	# pkg_add fails before it changes anything, and after
	rm -rf "${P:?}"/*; (cd $P && tar xpf /usr/one.tar); hash -r; mkdir -p /tmp/fake
	echo user >> $P/share/mpkg-test/zlib/both
	printf '#!/bin/sh\nexit 1\n' > /tmp/fake/pkg_add; chmod +x /tmp/fake/pkg_add
	PATH=/tmp/fake:$PATH mpkg -y -q upgrade zlib > /tmp/o2 2>&1 && bad "failing pkg_add" ||
	    { says "^mpkg: pkg_add zlib.* failed$" && [ ! -e $S/journal ] && pkg_info -qe zlib && ok "pkg_add failed, nothing changed: $(tail -1 /tmp/o2)" || { bad "failing pkg_add:"; cat /tmp/o2; }; }
	printf '#!/bin/sh\nrm %s\nexit 1\n' $P/share/mpkg-test/zlib/old > /tmp/fake/pkg_add
	PATH=/tmp/fake:$PATH mpkg -y -q upgrade > /tmp/o2 2>&1; PATH=/tmp/fake:$PATH mpkg -y -q upgrade zlib > /tmp/o2 2>&1
	says 'incomplete now' && [ -e $S/journal ] && ok "pkg_add failed half way: kept for mpkg repair" || { bad "half way:"; cat /tmp/o2; }
	mpkg -y -q upgrade > /tmp/o2 2>&1; same "and finished"
fi
rm -f /usr/one.tar
if [ $fails = 0 ]; then echo INTERRUPT-OK; else echo "INTERRUPT: $fails failed"; fi
