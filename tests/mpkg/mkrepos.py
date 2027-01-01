#!/usr/bin/env python3
"""mkrepos.py PKGDIR OUT - the repositories test-mpkg.sh serves, from the
packages in PKGDIR (build/amd64/packages/All), each OUT/<name>/:
  good  the dependency closures of mpkg, lazygit, fontconfig and
        shared-mime-info, signed
  bad   good with a broken signature            (mpkg update must refuse)
  evil  good's signed index, zlib's file swapped (mpkg install must refuse)
  next  good with the next nb<N> of zlib (same files) (mpkg upgrade)
  one   good, each package with two more files, share/mpkg-test/NAME/{old,both}
  two   the next nb<N> of each package in one, "old" gone, "new" new and
        "both" changed: a mixture of two versions shows (interrupt.sh)
Signing: pkg/signrepo.sh (the minix-ports key)."""
import hashlib
import importlib.util
import io
import os
import shutil
import subprocess
import sys
import tarfile

HERE = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
spec = importlib.util.spec_from_file_location("mkpkgs", os.path.join(HERE, "pkg/mkpkgs.py"))
mkpkgs = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mkpkgs)


def closure(pkgdir, names):
    out = subprocess.run([sys.executable, os.path.join(HERE, "pkg/closure.py"),
                          os.path.join(pkgdir, "pkg_summary.gz")] + names,
                         check=True, capture_output=True, text=True).stdout
    return out.split()


def index(d, sign=True):
    # write_summary(out) works on out/All: give it a parent with All -> d
    parent = d + ".idx"
    os.makedirs(parent, exist_ok=True)
    link = os.path.join(parent, "All")
    if not os.path.islink(link):
        os.symlink(os.path.abspath(d), link)
    mkpkgs.write_summary(parent)
    shutil.rmtree(parent)
    if sign:
        subprocess.run([os.path.join(HERE, "pkg/signrepo.sh"), d], check=True,
                       stdout=subprocess.DEVNULL)


def bump(src, dst, newname, more=()):
    """Copy package src to dst with @name newname and the (path, text) files."""
    with tarfile.open(src, "r:gz") as tin, tarfile.open(dst, "w:gz") as tout:
        for ti in tin:
            data = tin.extractfile(ti).read() if ti.isfile() else None
            if ti.name == "+CONTENTS":
                lines = data.decode().split("\n")
                lines = ["@name " + newname if l.startswith("@name ") else l for l in lines]
                text = "\n".join(lines).rstrip("\n") + "\n"
                for path, t in more:
                    text += "%s\n@comment MD5:%s\n" % (path, hashlib.md5(t.encode()).hexdigest())
                data = text.encode()
                ti.size = len(data)
            tout.addfile(ti, io.BytesIO(data) if data is not None else None)
        for path, t in more:
            ti = tarfile.TarInfo(path)
            ti.size, ti.mode, ti.uname, ti.gname = len(t), 0o644, "root", "wheel"
            tout.addfile(ti, io.BytesIO(t.encode()))


def next_rev(f):
    base, _, rev = f[:-4].partition("nb")
    return "%snb%d" % (base, int(rev or 0) + 1)


def main():
    pkgdir, out = sys.argv[1], sys.argv[2]
    shutil.rmtree(out, ignore_errors=True)
    files = sorted(set(closure(pkgdir, ["mpkg", "lazygit", "fontconfig", "shared-mime-info"])))
    good = os.path.join(out, "good")
    os.makedirs(good)
    for f in files:
        shutil.copy(os.path.join(pkgdir, f), good)
    index(good)
    bad = os.path.join(out, "bad")
    shutil.copytree(good, bad)
    sig = open(os.path.join(bad, "pkg_summary.gz.sig")).read()
    open(os.path.join(bad, "pkg_summary.gz.sig"), "w").write(
        ("0" if sig[0] != "0" else "1") + sig[1:])
    evil = os.path.join(out, "evil")
    shutil.copytree(good, evil)
    z = [f for f in files if f.startswith("zlib-")][0]
    g = [f for f in files if f.startswith("gcc-runtime-")][0]
    shutil.copy(os.path.join(good, g), os.path.join(evil, z))
    nxt = os.path.join(out, "next")
    shutil.copytree(good, nxt)
    os.unlink(os.path.join(nxt, z))
    new = next_rev(z)
    bump(os.path.join(good, z), os.path.join(nxt, new + ".tgz"), new)
    index(nxt)
    one, two = os.path.join(out, "one"), os.path.join(out, "two")
    os.makedirs(one)
    os.makedirs(two)
    for f in files:
        d = "share/mpkg-test/%s/" % f[:-4].rpartition("-")[0]
        bump(os.path.join(good, f), os.path.join(one, f), f[:-4],
             [(d + "old", "one\n"), (d + "both", "one\n")])
        bump(os.path.join(good, f), os.path.join(two, next_rev(f) + ".tgz"), next_rev(f),
             [(d + "both", "two\n"), (d + "new", "two\n")])
    index(one)
    index(two)
    print("mkrepos: %d packages: %s" % (len(files), " ".join(files)))


if __name__ == "__main__":
    main()
