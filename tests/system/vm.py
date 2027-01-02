"""A MINIX guest on a disk image of its own, started as a user's computer is:
BIOS, boot loader, menu.  Serial console on a socket."""
import atexit, os, re, signal, socket, subprocess, tempfile, time


class VM:
    def __init__(self, img, log, mem=1024, smp=2):
        self.img, self.mem, self.smp = img, mem, smp
        self.logf = open(log, "ab")
        self.q = None

    def start(self, pick=None):
        """pick: text of a menu entry; None: wait for the default."""
        t = self.tmp = tempfile.mkdtemp(prefix="su-vm-")
        with open(t + "/port", "wb") as f:
            f.write((0x3f8).to_bytes(2, "little"))
        self.buf, self.pos = "", 0
        self.logf.write(b"\n==== power on\n")
        self.q = subprocess.Popen(
            ["qemu-system-x86_64", "-m", str(self.mem), "-smp", str(self.smp), "-display", "none", "-S",
             "-accel", "kvm", "-global", "kvm-pit.lost_tick_policy=discard",
             "-serial", "unix:%s/s,server=on,wait=off" % t, "-monitor", "unix:%s/m,server=on,wait=off" % t,
             "-drive", "file=%s,format=raw,if=ide,index=0,media=disk,cache=writeback" % self.img,
             "-fw_cfg", "name=etc/sercon-port,file=%s/port" % t,
             "-netdev", "user,id=net0", "-device", "e1000,netdev=net0"],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=self.logf)
        atexit.register(lambda q=self.q: q.poll() is None and q.kill())
        self.s = self.sock("s")
        self.s.settimeout(0.2)
        self.monitor("cont")
        if pick:
            self.menu(pick)

    def menu(self, pick):
        n = self.expect(r"(\d+)\. [^\n]*" + re.escape(pick), 60).group(1)
        self.expect("Choose an option", 20)
        self.s.sendall(n.encode())

    def sock(self, n):
        for _ in range(100):
            s = socket.socket(socket.AF_UNIX)
            try:
                s.connect(self.tmp + "/" + n)
                return s
            except OSError:
                s.close()
                time.sleep(0.05)
        raise Exception("no qemu")

    def monitor(self, c, wait=0.3):
        s = self.sock("m")
        s.settimeout(wait)
        s.sendall((c + "\n").encode())
        o = b""
        try:
            while True:
                d = s.recv(65536)
                if not d:
                    break
                o += d
        except OSError:
            pass
        s.close()
        return o.decode(errors="replace")

    def screen(self):
        o, c = self.monitor("xp /2000xh 0xb8000", 1), ""
        for l in o.splitlines():
            if l.startswith("00000000000b8"):
                c += "".join(chr(int(w, 16) & 0xff) if 32 <= int(w, 16) & 0xff < 127 else " " for w in l.split(":")[1].split())
        return "\n".join(x for x in (c[i:i + 80].rstrip() for i in range(0, len(c), 80)) if x)

    def pump(self):
        try:
            d = self.s.recv(65536)
        except socket.timeout:
            return
        except OSError:
            d = b""
        if not d:
            time.sleep(0.1)
            return
        self.logf.write(d)
        self.logf.flush()
        self.buf += d.decode("latin-1").replace("\r", "")

    def expect(self, rx, t):
        r, e = re.compile(rx, re.M), time.time() + t
        while True:
            m = r.search(self.buf, self.pos)
            if m:
                self.pos = m.end()
                return m
            if time.time() > e:
                raise Exception("no %r in %d s; serial: %r\nscreen:\n%s" % (rx, t, self.buf[-300:], self.screen() if self.q.poll() is None else "off"))
            if self.q.poll() is not None and not self.s_open():
                raise Exception("no %r: power is off" % rx)
            self.pump()

    def s_open(self):
        n = len(self.buf)
        self.pump()
        return len(self.buf) > n

    def login(self, t=90):
        self.expect(r"login: ?$", t)
        time.sleep(0.3)
        for _ in range(4):
            self.s.sendall(b"root\n")
            try:
                self.expect(r"^\S{0,20}# ?$", 10)
                break
            except Exception:
                pass
        else:
            raise Exception("no login")
        self.run("stty -echo; PS1=; PATH=$PATH:/usr/pkg/bin:/usr/pkg/sbin; export PATH", 20)

    def run(self, c, t=60):
        self.n = getattr(self, "n", 0) + 1
        self.s.sendall(("%s; echo \"@%d=\"$?\n" % (c, self.n)).encode())
        a = self.pos
        m = self.expect(r"^(.*)@%d=(\d+)$" % self.n, t)
        return int(m.group(2)), self.buf[a:m.start()].strip("\n") + "\n" + m.group(1)

    def send(self, c):
        self.s.sendall((c + "\n").encode())

    def cut(self):
        """The power fails."""
        if self.q.poll() is None:
            self.q.send_signal(signal.SIGKILL)
        self.q.wait()
        self.s.close()

    def off(self, t=90):
        self.send("shutdown -p now")
        self.wait_off(t)

    def wait_off(self, t):
        e = time.time() + t
        while self.q.poll() is None:
            self.pump()
            if time.time() > e:
                s = self.screen()
                self.cut()
                raise Exception("did not power off:\n" + s)
        self.s.close()
