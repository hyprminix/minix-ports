# snap.sh FILE: every file, link and directory of the system
{ for d in / /usr; do
	find $d -xdev ! -path '/tmp/*' ! -path '/dev/*' ! -path '/proc/*' ! -path '/usr/pkg/var/cache/*' ! -path '/usr/pkg/var/db/mpkg*' \
	    ! -path '/usr/tmp/*' ! -path '/root/*' ! -path '/var/run/*' ! -path '/usr/log/*' ! -path '/usr/run/*' > /tmp/all
	while read f; do
		if [ -h "$f" ]; then echo "link $f $(readlink "$f")"; elif [ -d "$f" ]; then echo "dir $f"; fi
	done < /tmp/all
	# (names of devices are in the list, and left out here)
	while read f; do [ -f "$f" ] && [ ! -h "$f" ] && echo "$f"; done < /tmp/all > /tmp/files
	xargs stat -f '%Sp %u %g %N' < /tmp/files
	xargs cksum < /tmp/files
done; } | sort > $1; wc -l $1
