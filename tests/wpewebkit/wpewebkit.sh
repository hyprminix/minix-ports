#!/bin/sh
# wpewebkit.sh - Phase 13.6 gate, run in the guest by test-wpewebkit.sh.
#   jsc        the JavaScriptCore shell (C_LOOP) runs jsc-gate.js; its
#              output must match jsc-gate.expected
#   page       wk-probe (headless WebKit, WPEBackend-fdo in SHM mode, Mesa
#              software EGL in the web process) loads a local page: its
#              scripts run (DOM, a Web Worker thread), the evaluated result
#              matches, the frame it draws is mostly the page's green, and
#              GLib logs no warnings
#   https      (unless NONET=1) wk-probe loads $NETURL through the network
#              process (libsoup, glib-networking/OpenSSL) and reads the title
#   sandbox    the extension wk-hostile.c does in the web process what a page
#              must not be able to do; and it asks the network process for a
#              local file, for a page from the network
#   storage    a site keeps data between two runs, and a file is downloaded
# Prints WPEWEBKIT-OK.
unset LD_LIBRARY_PATH
ulimit -c 0
PATH=/usr/pkg/bin:$PATH; export PATH
NETURL=${NETURL:-https://example.com/}
NETTITLE=${NETTITLE:-Example Domain}
JSC=/usr/pkg/libexec/wpe-webkit-2.0/jsc
rm -rf /tmp/wk; cp -R /mnt/wk /tmp/wk
export XDG_RUNTIME_DIR=/tmp/xdg HOME=/tmp/wkhome
rm -rf $XDG_RUNTIME_DIR $HOME; mkdir -m 700 $XDG_RUNTIME_DIR; mkdir -p $HOME
# The web process draws with Mesa's software rasterizer into wl_shm buffers.
export LIBGL_ALWAYS_SOFTWARE=1
fails=0
ok() { echo "WPEWEBKIT: ok   $1"; }
bad() { echo "WPEWEBKIT: FAIL $1"; fails=$((fails+1)); }

# jsc
if $JSC /tmp/wk/jsc-gate.js > /tmp/wk/jsc.out 2>&1 &&
    cmp -s /tmp/wk/jsc.out /tmp/wk/jsc-gate.expected; then
	ok "jsc: jsc-gate.js output matches"
else
	bad "jsc: jsc-gate.js"
	diff /tmp/wk/jsc-gate.expected /tmp/wk/jsc.out | head -20
fi

# page
/mnt/bin/wk-probe -t 300 -c 00c000 -s /tmp/wk/a.ppm file:///tmp/wk/a.html \
    "document.title + '|' + document.getElementById('r').textContent + '|' + navigator.userAgent" \
    > /tmp/wk/probe-a.out 2>&1
rc=$?
cat /tmp/wk/probe-a.out | sed 's/^/  /'
if [ $rc -eq 0 ]; then ok "page: probe exit 0"; else bad "page: probe exit $rc"; fi
if grep -q '^PROBE: js=WK-A|sum=500500 worker=5050|Mozilla/5.0 (X11; Minix [^)]*) ' /tmp/wk/probe-a.out; then
	ok "page: scripts and worker ran"
else
	bad "page: script result"
fi
# GLib reports failing system calls (poll() EFAULT once) as warnings.
if grep -E -q 'GLib[-A-Za-z]*-(WARNING|CRITICAL)' /tmp/wk/probe-a.out; then
	bad "page: GLib warnings"
else
	ok "page: no GLib warnings"
fi
share=$(sed -n 's/^PROBE: colour 00c000 \([0-9]*\)%$/\1/p' /tmp/wk/probe-a.out)
if [ -n "$share" ] && [ "$share" -ge 60 ]; then
	ok "page: frame is the page's green ($share%)"
else
	bad "page: frame colour (${share:-none}%)"
fi

# sandbox
export WK_STEAL=/tmp/wk/secret.txt
echo other > /dev/shm/wk-other
WK_TRY=1 /mnt/bin/wk-probe -t 300 -e /usr/pkg/lib/wk-hostile \
    file:///tmp/wk/a.html > /tmp/wk/probe-s.out 2>&1
rc=$?
sed 's/^/  /' /tmp/wk/probe-s.out
if [ $rc -eq 0 ] && grep -q '^HOSTILE: done' /tmp/wk/probe-s.out &&
    ! grep -q '^HOSTILE: FAIL' /tmp/wk/probe-s.out; then
	ok "sandbox: the web process is limited"
else
	bad "sandbox: the web process"
fi
rm -f /dev/shm/wk-other
# The web process is ended for this; WebKit loads the page once more.
/usr/libexec/httpd -b -I 8099 /tmp/wk/www
/mnt/bin/wk-probe -t 30 -e /usr/pkg/lib/wk-hostile \
    http://127.0.0.1:8099/h.html > /tmp/wk/probe-h.out 2>&1
sed 's/^/  /' /tmp/wk/probe-h.out
if grep -q '^HOSTILE: asking' /tmp/wk/probe-h.out &&
    ! grep -q 'wk-secret' /tmp/wk/probe-h.out &&
    { grep -E -q 'js=REFUSED|web process terminated' /tmp/wk/probe-h.out ||
    [ "$(grep -c '^PROBE: committed' /tmp/wk/probe-h.out)" -ge 2 ]; }; then
	ok "sandbox: no local files for pages from the network"
else
	bad "sandbox: local file for a page from the network"
fi

# storage
for i in 1 2; do
	/mnt/bin/wk-probe -t 60 http://127.0.0.1:8099/s.html \
	    > /tmp/wk/probe-$i.out 2>&1
	sed 's/^/  /' /tmp/wk/probe-$i.out
done
if grep -q 'js=WAS ,,false$' /tmp/wk/probe-1.out &&
    grep -q 'js=WAS local,blob,' /tmp/wk/probe-2.out; then
	ok "storage: the data of a site is kept"
else
	bad "storage: the data of a site"
fi
if [ "$(cat $HOME/Downloads/wk-file.bin)" = wk-download ] &&
    [ "$(cat $HOME/Downloads/wk-file-1.bin)" = wk-download ]; then
	ok "storage: download, and the second one takes another name"
else
	bad "storage: download"; ls -lR $HOME | head -40
fi

# https
if [ "${NONET:-0}" != 1 ]; then
	if dhcpcd -qM -4 -w em0; then
		/mnt/bin/wk-probe -t 300 "$NETURL" "document.title" \
		    > /tmp/wk/probe-n.out 2>&1
		rc=$?
		cat /tmp/wk/probe-n.out | sed 's/^/  /'
		if [ $rc -eq 0 ] &&
		    grep -q "^PROBE: js=$NETTITLE\$" /tmp/wk/probe-n.out; then
			ok "https: $NETURL title \"$NETTITLE\""
		else
			bad "https: $NETURL"
		fi
	else
		bad "dhcp"
	fi
fi

if [ $fails -eq 0 ]; then echo "WPEWEBKIT-OK"; else echo "WPEWEBKIT: $fails failures"; fi
