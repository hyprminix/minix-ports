#!/usr/bin/env python3
"""mock.py SETS OUT [big]: a made-up next release: SETS with changes of every
kind.  big: every program and library differs too."""
import io, os, sys, tarfile, shutil
src, out, big = sys.argv[1], sys.argv[2], len(sys.argv) > 3
shutil.rmtree(out, ignore_errors=True); os.makedirs(out)
for f in sorted(os.listdir(src)):
    if not f.endswith(".tgz"): continue
    n = f[:-4]
    if n not in ("minix-base",) and not (big and n == "minix-comp"):
        os.symlink(os.path.realpath(os.path.join(src, f)), os.path.join(out, f)); continue
    with tarfile.open(os.path.join(src, f)) as i, tarfile.open(os.path.join(out, f), "w:gz", compresslevel=1) as o:
        def put(name, data, mode=0o644, like=None):
            t = tarfile.TarInfo(name); t.size = len(data); t.mode = mode; t.uname, t.gname = "root", "wheel"
            o.addfile(t, io.BytesIO(data))
        for m in i:
            d = i.extractfile(m).read() if m.isfile() else None
            p = m.name[2:]
            if p == "usr/bin/cal": continue                       # gone
            if p == "usr/bin/banner":                            # a link now
                m = tarfile.TarInfo("./usr/bin/banner"); m.type = tarfile.SYMTYPE; m.linkname = "ncal2"; m.uname, m.gname = "root", "wheel"
                o.addfile(m); continue
            if p in ("etc/rc.subr", "etc/profile", "etc/hosts", "etc/rc.d/local", "etc/shrc"): d += b"# new in this release\n"
            if p == "usr/bin/su": d += b"new"
            if p == "etc/master.passwd": d += b"_sutest:*:41:41::0:0:New here:/nonexistent:/sbin/nologin\n"
            if p == "etc/group": d += b"_sutest:*:41:\n"
            if big and d and d[:4] == b"\x7fELF" and not p.endswith(".o"): d += b"big"
            if d is not None: m.size = len(d)
            o.addfile(m, io.BytesIO(d) if d is not None else None)
        if n == "minix-base":
            t = tarfile.TarInfo("./usr/share/sutest"); t.type = tarfile.DIRTYPE; t.mode = 0o755; t.uname, t.gname = "root", "wheel"; o.addfile(t)
            put("./usr/share/sutest/file", b"new file\n"); put("./usr/bin/ncal2", b"#!/bin/sh\necho new program\n", 0o755)
            h = tarfile.TarInfo("./usr/bin/ncal3"); h.type = tarfile.LNKTYPE; h.linkname = "./usr/bin/ncal2"; h.uname, h.gname = "root", "wheel"; o.addfile(h)
