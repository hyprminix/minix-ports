#!/usr/bin/env python3
"""mksystem.py - make what "mpkg system upgrade" upgrades a system to.

From the sets of a finished OS build (build.sh release) and, for a
distribution, its changes (the image's DISTRO_HOOK), writes to --out:

  system-ARCH, system-ARCH.sig   version and checksums, signed (ed25519)
  system-VERSION-ARCH-index.gz   every file: mode, owner, checksum
  system-VERSION-ARCH-new.tgz    the kernel, and contents that are new since the
                                 release before
  system-VERSION-ARCH-all.tgz    the rest; needed by upgrades from older ones

local/mpkg/src/system.rs has the formats and how they are used.

--released is a directory with VERSION.gz for each earlier release: its
files and their checksums.  From them come the list of files to remove, and
which files in /etc are as we delivered them.  The one for this version is
written there too with --record (do that when it is released, and commit it).

  mksystem.py --sets OBJ/releasedir/amd64/binary/sets --version 4.0.15 \\
      --released DIR --out DIR [--hook brand.sh] [--packages URL] [--from V]
"""
import argparse, glob, gzip, hashlib, io, os, re, subprocess, sys, tarfile, tempfile

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ARCH = "amd64"
# Made or changed on each computer: never touched.
LOCAL = re.compile(r"etc/(passwd|master\.passwd|group|s?pwd\.db|fstab|hostname\.file|utmp|mtab)$|usr/log/|usr/adm/|"
                   r"var/(log|run|spool|mail)/|boot\.cfg$|etc/mtree/set\.minix-kernel$|var/db/obsolete/minix-kernel$")
# The system's, though someone may have edited it: theirs is kept in /etc/saved
TEXT = re.compile(r"etc/(rc|rc\.(subr|minix|cd|shutdown)|rc\.d/.*|rs\..*|system\.conf(\.d/.*)?|services|protocols|"
                  r"devmand/.*|openssl/cert\.pem)$|usr/etc/")
SYSTEM = re.compile(r"etc/(mtree/.*|release|os-release|defaults/.*)$")
CONFIG = re.compile(r"(etc|root)/|\.[^/]*$")


def die(msg):
    sys.exit("mksystem: " + msg)


def kind(path):
    if SYSTEM.match(path):
        return "file"
    if TEXT.match(path):
        return "text"
    return "config" if CONFIG.match(path) else "file"


def version(v):
    return [int(n) for n in v.split(".")]


class System:
    def __init__(self, a):
        self.data = {}      # sha -> bytes
        self.sets = []      # (set, [(path, type, ...)])
        self.accounts = {}
        base = self.read(os.path.join(a.sets, "minix-base.tgz"))
        for f in ("etc/master.passwd", "etc/group"):
            self.accounts[f] = self.data[base[f][4]].decode().splitlines()
        ids = {f: {l.split(":")[0]: l.split(":")[2] for l in t} for f, t in self.accounts.items()}
        self.uid, self.gid = ids["etc/master.passwd"], ids["etc/group"]
        kernel = self.read(os.path.join(a.sets, "minix-kernel.tgz"))
        boot = {"boot/minix/" + a.version: kernel["boot/minix"]}
        for p, n in kernel.items():
            if p.startswith("boot/minix/.temp/"):
                boot[p.replace(".temp", a.version)] = n
        if "usr/mdec/boot_monitor" in base:     # as the image script does
            n = base["usr/mdec/boot_monitor"]
            boot["boot_monitor"] = (n[0], 0o755) + n[2:]
        self.sets = [("", boot), ("minix-base", base)]
        for t in sorted(glob.glob(os.path.join(a.sets, "*.tgz"))):
            n = os.path.basename(t)[:-4]
            if n not in ("minix-base", "minix-kernel"):
                self.sets.append((n, self.read(t)))
        if a.hook:
            self.hook(a, base)
        seen = {}
        for _, s in self.sets:
            for p in [p for p in s if LOCAL.match(p)]:
                del s[p]
            for p, n in list(s.items()):
                if re.search(r"\s", p):
                    die("%r: a name with a space" % p)
                if p in seen and n[0] != "dir":
                    die("%s is in two sets" % p)
                seen[p] = n
                # another name of a file that is the user's: a file of its own
                if n[0] == "hard" and kind(p) != "file" or n[0] == "hard" and kind(n[1]) != "file":
                    s[p] = s[n[1]]

    def read(self, tgz):
        out = {}
        with tarfile.open(tgz) as t:
            for m in t:
                p = os.path.normpath(m.name)
                if p == ".":
                    continue
                if m.isdir():
                    out[p] = ("dir", m.mode & 0o7777, m.uname, m.gname)
                elif m.issym():
                    out[p] = ("link", m.linkname)
                elif m.islnk():
                    out[p] = ("hard", os.path.normpath(m.linkname))
                elif m.isfile():
                    d = t.extractfile(m).read()
                    sha = hashlib.sha256(d).hexdigest()
                    self.data[sha] = d
                    out[p] = ("file", m.mode & 0o7777, m.uname, m.gname, sha)
                else:
                    die("%s: %s is not a file, a link or a directory" % (tgz, p))
        return out

    def hook(self, a, base):
        """Run the distribution's hook on a copy of what is not in /usr."""
        with tempfile.TemporaryDirectory() as t:
            for p, n in base.items():
                f = os.path.join(t, p)
                if p.startswith("usr/"):
                    continue
                os.makedirs(os.path.dirname(f), exist_ok=True)
                if n[0] == "dir":
                    os.makedirs(f, exist_ok=True)
                elif n[0] == "file":
                    open(f, "wb").write(self.data[n[4]])
            subprocess.run([os.path.abspath(a.hook), t], check=True, env=dict(os.environ, RELEASE_VERSION=a.version))
            there = set()
            for d, _, files in os.walk(t):
                for f in files:
                    f = os.path.join(d, f)
                    p = os.path.relpath(f, t)
                    there.add(p)
                    data = open(f, "rb").read()
                    sha = hashlib.sha256(data).hexdigest()
                    old = base.get(p, ("file", 0o644, "root", "wheel", ""))
                    if old[0] == "file" and old[4] != sha:
                        self.data[sha] = data
                        base[p] = old[:4] + (sha,)
            for p in [p for p, n in base.items() if n[0] == "file" and not p.startswith("usr/") and p not in there]:
                del base[p]

    def manifest(self):
        """For later releases: what this one had."""
        out = []
        for _, s in self.sets:
            for p, n in s.items():
                out.append({"dir": "dir - ", "link": "link - ", "hard": "hard - "}.get(n[0], "file %s " % n[-1]) + p)
        return "\n".join(sorted(out, key=lambda l: l.split(" ", 2)[2])) + "\n"

    def index(self, where, old):
        """The list for mpkg.  where: sha -> number of its archive."""
        out, new = ["mpkg system index 1"], set()
        for name, s in self.sets:
            out.append("set " + name if name else "set")
            for want in (("dir",), ("file",), ("link", "hard")):
                for p, n in s.items():
                    if n[0] not in want:
                        continue
                    new.add(p)
                    own = "%o %s %s" % (n[1], self.uid[n[2]], self.gid[n[3]]) if n[0] in ("dir", "file") else ""
                    if n[0] == "dir":
                        out.append("dir %s %s" % (own, p))
                    elif n[0] == "file":
                        out.append("%s %s %d %s %d %s" % (kind(p), own, len(self.data[n[4]]), n[4], where[n[4]], p))
                    else:
                        out.append("%s %s %s" % (n[0], n[1], p))
        gone, known = set(), set()
        for m in old.values():
            for p, (k, sha) in m.items():
                if p not in new and not p.startswith("boot/minix/"):
                    gone.add(p)
                elif k == "file" and kind(p) != "file":
                    known.add((p, sha))
        out += ["known %s %s" % (sha, p) for p, sha in sorted(known)]
        # what is in a directory goes before it
        out += ["gone " + p for p in sorted(gone, reverse=True)]
        for k, f in (("user", "etc/master.passwd"), ("group", "etc/group")):
            out += ["%s %s" % (k, l) for l in self.accounts[f] if l]
        return "\n".join(out + ["end"]) + "\n", gone


def read_manifest(f):
    out = {}
    for l in gzip.open(f, "rt"):
        k, sha, p = l.rstrip("\n").split(" ", 2)
        out[p] = (k, sha)
    return out


def gz(data, f):
    with open(f, "wb") as o, gzip.GzipFile("", "wb", 9, o, 0) as z:
        z.write(data)


def blob(k, f):
    d = open(f, "rb").read()
    return "%s %s %d %s\n" % (k, os.path.basename(f), len(d), hashlib.sha256(d).hexdigest())


def sign(f, key, test):
    pub = subprocess.run(["openssl", "pkey", "-in", key, "-pubout", "-outform", "DER"],
                         check=True, capture_output=True).stdout[-32:].hex()
    if not test and pub not in open(os.path.join(HERE, "local/mpkg/keys/minix-ports.pub")).read().split():
        die("%s is not the key mpkg trusts" % key)
    s = subprocess.run(["openssl", "pkeyutl", "-sign", "-inkey", key, "-rawin", "-in", f],
                       check=True, capture_output=True).stdout
    open(f + ".sig", "w").write(s.hex() + "\n")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for o in ("--sets", "--version", "--released", "--out"):
        ap.add_argument(o, required=True)
    ap.add_argument("--hook")
    ap.add_argument("--packages")
    ap.add_argument("--from", dest="since", help="oldest version that can be upgraded (default: oldest in --released)")
    ap.add_argument("--record", action="store_true", help="write RELEASED/VERSION.gz")
    ap.add_argument("--record-only", action="store_true", help="... and nothing else")
    ap.add_argument("--key", default=os.environ.get("MPKG_SIGNING_KEY",
                    os.path.expanduser("~/.config/minix-ports/pkg-signing-key.pem")))
    ap.add_argument("--test", action="store_true", help="a key that mpkg does not trust by itself is fine")
    a = ap.parse_args()
    s = System(a)
    if a.record or a.record_only:
        os.makedirs(a.released, exist_ok=True)
        gz(s.manifest().encode(), os.path.join(a.released, a.version + ".gz"))
        if a.record_only:
            return
    old = {os.path.basename(f)[:-3]: f for f in glob.glob(os.path.join(a.released, "*.gz"))}
    old = {v: read_manifest(f) for v, f in old.items() if version(v) < version(a.version)}
    if not old:
        die("no earlier release in " + a.released)
    last = max(old, key=version)
    had = {sha for k, sha in old[last].values() if k == "file"}
    need = {n[4] for _, x in s.sets for n in x.values() if n[0] == "file"}
    # a kernel has a directory of its own in /boot, so all of it is always new
    had -= {n[4] for n in s.sets[0][1].values() if n[0] == "file"}
    parts = {"new": sorted(need - had), "all": sorted(need & had)}
    os.makedirs(a.out, exist_ok=True)
    stem = os.path.join(a.out, "system-%s-%s-" % (a.version, ARCH))
    where = {sha: i for i, p in enumerate(parts.values()) for sha in p}
    text, gone = s.index(where, old)
    gz(text.encode(), stem + "index.gz")
    for name, shas in parts.items():
        b = io.BytesIO()
        with tarfile.open(fileobj=b, mode="w", format=tarfile.USTAR_FORMAT) as t:
            for sha in shas:
                i = tarfile.TarInfo(sha)
                i.size = len(s.data[sha])
                t.addfile(i, io.BytesIO(s.data[sha]))
        gz(b.getvalue(), stem + name + ".tgz")
    base = [n for n in dict(s.sets)["minix-base"].items() if n[0] == "etc/os-release"]
    rel = dict(l.split("=", 1) for l in s.data[base[0][1][4]].decode().splitlines() if "=" in l) if base else {}
    head = "mpkg system 1\nid %s\nname %s\nversion %s\narch %s\nfrom %s\npackages %s\n" % (
        rel.get("ID", "minix").strip('"'), rel.get("NAME", "MINIX").strip('"'), a.version, ARCH,
        a.since or min(old, key=version),
        a.packages or "https://github.com/hyprminix/minix-ports/releases/download/packages-minix-%s-%s" % (a.version, ARCH))
    f = os.path.join(a.out, "system-" + ARCH)
    open(f, "w").write(head + blob("index", stem + "index.gz") +
                       "".join(blob("archive", stem + n + ".tgz") for n in parts))
    sign(f, a.key, a.test)
    print("mksystem: %s since %s: %d files, %d new or changed (%.1f MB to download), %d gone" % (
        a.version, last, len(need), len(parts["new"]), os.path.getsize(stem + "new.tgz") / 1e6, len(gone)))
    now = {p: n[4] for _, x in s.sets for p, n in x.items() if n[0] == "file"}
    if old[last].get("usr/bin/MAKEDEV", ("", ""))[1] != now.get("usr/bin/MAKEDEV"):
        print("mksystem: WARNING: MAKEDEV changed: an upgrade does not make new devices in /dev")


if __name__ == "__main__":
    main()
