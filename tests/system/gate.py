#!/usr/bin/env python3
"""gate.py OLD_IMAGE SETS VERSION WORK - see test-system.sh.

Env: CUTS (how many power cuts, default 24), GUESTS (at the same time, 8),
MPKG_PACKAGES (default build/amd64/packages/All), RELEASED and HOOK
(hyprminix's system/released and branding/brand.sh)."""
import concurrent.futures, functools, http.server, os, re, shutil, subprocess, sys, threading, time
HERE = os.path.dirname(os.path.abspath(__file__))
PORTS = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
from vm import VM

OLDIMG, SETS, NEW, W = sys.argv[1:5]
PKGS = os.environ.get("MPKG_PACKAGES", PORTS + "/build/amd64/packages/All")
RELEASED = os.environ.get("RELEASED", PORTS + "/../hyprminix/system/released")
HOOK = os.environ.get("HOOK", PORTS + "/../hyprminix/branding/brand.sh")
HARNESS = PORTS + "/../minix/releasetools/x86_qemu.py"
WWW, KEY = W + "/www", W + "/test.pem"
fails = []


def say(good, what, more=""):
    print("SYSTEM: %s %s%s" % ("ok  " if good else "FAIL", what, "" if good else "\n" + str(more)[-1500:]), flush=True)
    if not good:
        fails.append(what)


def sh(*c, **k):
    return subprocess.run(c, check=True, **k)


def copy(a, b):
    sh("cp", "--reflink=auto", "%s/%s.img" % (W, a) if "/" not in a else a, "%s/%s.img" % (W, b))
    return "%s/%s.img" % (W, b)


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True


def serve():
    class H(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *a):
            pass
    s = Server(("127.0.0.1", 0), functools.partial(H, directory=WWW))
    threading.Thread(target=s.serve_forever, daemon=True).start()
    return "http://10.0.2.2:%d" % s.server_address[1]


def sign(f):
    s = sh("openssl", "pkeyutl", "-sign", "-inkey", KEY, "-rawin", "-in", f, capture_output=True).stdout
    if os.path.lexists(f + ".sig"):
        os.unlink(f + ".sig")
    open(f + ".sig", "w").write(s.hex() + "\n")


def release(name, *big):
    """The release that is upgraded to: this build with made-up changes."""
    sets = W + "/sets-" + name
    sh(sys.executable, HERE + "/mock.py", SETS, sets, *big)
    sh(sys.executable, PORTS + "/pkg/mksystem.py", "--sets", sets, "--version", NEW, "--hook", HOOK, "--released", RELEASED,
       "--out", WWW + "/" + name, "--key", KEY, "--test", "--packages", URL + "/repos/two")


def variant(name, edit=None, signed=True, damage=None):
    """The small release with one thing wrong."""
    src, d = WWW + "/small", WWW + "/f-" + name
    os.makedirs(d)
    for f in os.listdir(src):
        os.symlink("../small/" + f, d + "/" + f)
    f = d + "/system-amd64"
    if edit:
        t = open(f).read()
        os.unlink(f)
        open(f, "w").write(re.sub(edit[0], edit[1], t, flags=re.M))
        if signed:
            sign(f)
    if damage:
        n = [n for n in os.listdir(src) if damage in n][0]
        b = bytearray(open(src + "/" + n, "rb").read())
        b[len(b) // 2] ^= 1
        os.unlink(d + "/" + n)
        open(d + "/" + n, "wb").write(b)
    return d


def guest(img, pick=None):
    v = VM(img, W + "/" + os.path.basename(img)[:-4] + ".log")
    v.start(pick)
    return v


def online(v):
    v.run("until ftp -Vo /tmp/x %s/test.pub > /dev/null 2>&1; do sleep 1; done" % URL)


def script(v, name, args="", t=300):
    """Run a script from here; its output."""
    online(v)
    rc, o = v.run("ftp -Vo /root/%s %s/%s > /dev/null; sh /root/%s %s" % (name, URL, name, name, args), t)
    return o.split('"$?\n')[-1].strip("\n")


def same(v, want):
    v.run("sh /root/snap.sh /root/now > /dev/null", 200)
    return v.run("sh /root/cmp.sh /root/%s /root/now" % want, 60)[1].split('"$?\n')[-1].strip()


def version(v):
    return v.run("uname -r")[1].split()[-1]


def prepare():
    """A computer with the old system, this mpkg, packages and changes by its user."""
    img = copy(OLDIMG, "prep")
    sh(sys.executable, HARNESS, "--arch", "amd64", "--image", img, "--persist", "--mem", "1024", "--net", "--raw", "--timeout", "170",
       "--cmd", "sed 's,^tty00.*,tty00 \"/usr/libexec/getty std.9600\" vt100 on secure,' /etc/ttys > /tmp/t && cat /tmp/t > /etc/ttys; "
       "echo minixrootpw=NO >> /etc/rc.conf; echo dhcpcd=YES >> /etc/rc.conf; update_bootcfg", "--log", W + "/prep0.log",
       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
    v = guest(img)
    v.login()
    online(v)
    mpkg = [f for f in os.listdir(WWW + "/repos/one") if f.startswith("mpkg-")][0]
    open(WWW + "/prep.sh", "w").write("""
mkdir -p /usr/pkg/etc/mpkg/keys; cp /tmp/x /usr/pkg/etc/mpkg/keys/test.pub
pkg_delete mpkg; pkg_add %s/repos/one/%s || exit 1
MPKG_REPO=%s/repos/one mpkg -y -q install lazygit fontconfig shared-mime-info || exit 1
echo '10.0.0.9 mine' >> /etc/hosts; echo '# mine' >> /etc/rc.d/local; rm /etc/shrc
echo "system = %s/small" > /usr/pkg/etc/mpkg.conf
for f in snap cmp; do ftp -Vo /root/$f.sh %s/$f.sh; done; sync; echo PREPARED
""" % (URL, mpkg, URL, URL, URL))
    o = script(v, "prep.sh")
    old = version(v)
    v.off()
    say("PREPARED" in o, "an installed %s" % old, o)
    return old


def images(name):
    """ready: before the upgrade, with its downloads; done: after it; ref: after the restart."""
    v = guest(copy("prep", "ready-" + name))
    v.login()
    v.run("echo 'system = %s/%s' > /usr/pkg/etc/mpkg.conf; sh /root/snap.sh /root/before" % (URL, name), 200)
    online(v)
    files = [f for f in os.listdir(WWW + "/" + name) if re.search("-(index|new)", f)]
    open(WWW + "/get-%s.sh" % name, "w").write(
        "mkdir -p /usr/pkg/var/cache/mpkg/system; cd /usr/pkg/var/cache/mpkg/system\n" +
        "".join("ftp -Vo %s %s/%s/%s\n" % (f, URL, name, f) for f in files) + "cd ..\n" +
        "".join("ftp -Vo %s %s/repos/two/%s\n" % (f, URL, f) for f in os.listdir(WWW + "/repos/two") if f.endswith(".tgz")) + "sync\n")
    script(v, "get-%s.sh" % name)
    v.off()
    v = guest(copy("ready-" + name, "done-" + name))
    v.login()
    online(v)
    v.send("mpkg -y system upgrade")
    t = v.expect(r"([0-9.]+ .?B) to download", 120).group(1)
    say(t == "0 B", "%s: needs nothing but the small archive" % name, t)
    v.expect("Installing ", 60)
    t = time.time()
    v.expect("Restart the computer", 300)
    t = time.time() - t
    v.run("sync")
    v.off()
    v = guest(copy("done-" + name, "ref-" + name))
    v.login(200)
    say(version(v) == NEW, "%s: %s runs after the restart (replacing the files took %.0f s)" % (name, NEW, t))
    o = v.run("mpkg -q list; cat /usr/pkg/share/mpkg-test/*/* | sort -u; id _sutest; ncal3; tail -1 /etc/saved/rc.d/local; "
              "tail -1 /etc/hosts; tail -1 /etc/hosts.new; ls -l /usr/bin/su; ls /usr/bin/cal /etc/shrc")[1]
    good = ["\ntwo\n", "uid=41", "new program", "# mine", "9 mine", "# new in this", "-r-sr-xr-x"]
    say(all(g in o for g in good) and "\none\n" not in o and o.count("No such file") == 2,
        "%s: packages, accounts, links, changed and removed files" % name, o)
    v.run("sh /root/snap.sh /root/want", 200)
    o = v.run("cat /root/want", 200)[1]
    lines = [l for l in o.split("\n") if re.match(r"(dir |link |\d+ \d+ /|[-l][-rwxstST]{9} )", l)]
    open(WWW + "/want-" + name, "w").write("\n".join(lines) + "\n")
    v.off()
    v = guest(copy("ref-" + name, "back-" + name), "Go back to")
    v.login(300)
    r = same(v, "before")
    say(version(v) == OLD and "SAME" in r, "%s: Go back to, in the boot menu: everything as before" % name, r)
    v.off()
    return t


def cut(job):
    n, name, phase, after = job
    img = copy({"files": "ready-", "packages": "done-", "back": "ref-"}[phase] + name, "cut-%d" % n)
    what, res = "power cut, %s %s after %.2f s" % (name, phase, after), []
    try:
        v = guest(img, "Go back to" if phase == "back" else None)
        if phase == "files":
            v.login()
            online(v)
            v.send("mpkg -y system upgrade")
            v.expect("Installing ", 120)
        end = time.time() + after
        while time.time() < end:
            v.pump()
        v.cut()
        if n % 3 == 0:      # and once more on the way
            v = guest(img)
            end = time.time() + 13 + n % 4
            while time.time() < end:
                v.pump()
            v.cut()
            what += ", twice"
        v = guest(img)
        v.login(300)
        if phase == "files" and version(v) == OLD and "pgrade" not in v.run("mpkg system")[1].split('"$?\n')[-1]:
            online(v)       # it had not begun
            v.run("mpkg -y system upgrade", 300)
        if "estart the computer" in v.run("mpkg system")[1]:
            v.send("sync; shutdown -r now")
            v.login(300)
        if phase == "back" and version(v) == NEW:
            v.send("sync; shutdown -r now")
            v.menu("Go back to")
            v.login(300)
        if phase != "back":
            online(v)
            v.run("ftp -Vo /tmp/w %s/want-%s > /dev/null; sort /tmp/w > /root/want" % (URL, name))
            res += [version(v) == NEW or version(v), same(v, "want")]
            v.send("sync; shutdown -r now")
            v.menu("Go back to")
            v.login(300)
        res += [version(v) == OLD or version(v), same(v, "before"), v.run("pkg_admin check")[0] == 0]
        v.off()
        os.unlink(img)
        say(all(r is True or "SAME" in str(r) for r in res), what, res)
    except Exception as e:
        say(False, what + " (disk image: %s)" % img, "%s %s" % (res, e))


def refusals():
    variant("sig", ("^from .*", "from 1.0"), signed=False)
    os.unlink(variant("unsigned") + "/system-amd64.sig")
    variant("id", ("^id .*", "id otheros"))
    variant("since", ("^from .*", "from " + NEW))
    variant("index", damage="index")
    variant("data", damage="-new")
    variant("same", ("^version .*", "version " + OLD))
    variant("old", ("^version .*", "version 1.0"))
    img = copy("prep", "refuse")
    v = guest(img)
    v.login()
    o = script(v, "refuse.sh", "%s %s %s" % (URL, OLD, NEW), 600)
    print("\n".join(l for l in o.split("\n")), flush=True)
    say("refusals passed" in o, "all refusals")
    v.send("sync; shutdown -r now")
    v.login(300)
    o = v.run("uname -r; mpkg -y system keep; ls /boot; cat /boot.cfg; mpkg -y system undo")[1].split('"$?\n')[-1]
    say(NEW in o and "previous" not in o and "Go back" not in o and "no older system" in o and "menu=Mine" in o,
        "keep: deletes the old system", o)
    v.off()


shutil.rmtree(W, ignore_errors=True)
os.makedirs(WWW)
for f in "snap.sh", "cmp.sh", "refuse.sh":
    shutil.copy(HERE + "/" + f, WWW)
sh("openssl", "genpkey", "-algorithm", "ed25519", "-out", KEY, stderr=subprocess.DEVNULL)
open(WWW + "/test.pub", "w").write(
    sh("openssl", "pkey", "-in", KEY, "-pubout", "-outform", "DER", capture_output=True).stdout[-32:].hex() + "\n")
URL = serve()
with concurrent.futures.ThreadPoolExecutor(int(os.environ.get("GUESTS", 8))) as ex:
    jobs = [ex.submit(release, "small"), ex.submit(release, "big", "big"),
            ex.submit(sh, sys.executable, PORTS + "/tests/mpkg/mkrepos.py", PKGS, WWW + "/repos", stdout=subprocess.DEVNULL)]
    [j.result() for j in jobs]
    OLD = prepare()
    r = ex.submit(refusals)
    took = dict(zip(("small", "big"), ex.map(images, ("small", "big"))))
    # from the start of the work to a little after its end (the restart takes
    # about 8 s before mpkg runs)
    n = int(os.environ.get("CUTS", 24))
    kinds = [("big", "files", 0, took["big"])] * 3 + [("small", "files", 0, took["small"])] + \
        [("small", "packages", 6, 14), ("small", "back", 6, 12), ("big", "back", 6, 22), ("big", "packages", 6, 14)]
    plan = []
    for k in range(n):
        name, phase, a, b = kinds[k % len(kinds)]
        plan.append((k, name, phase, a + (b - a) * ((k * 0.618) % 1)))
    list(ex.map(cut, plan))
    r.result()
for f in os.listdir(W):
    if f.endswith(".img") and not fails:
        os.unlink(W + "/" + f)
print("SYSTEM-OK" if not fails else "SYSTEM-FAILED: %d" % len(fails))
sys.exit(bool(fails))
