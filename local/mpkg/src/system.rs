//! The system itself: kernel, services, programs and libraries that do not
//! come from packages, upgraded in place.
//!
//! A release of the system has, next to its disk image:
//!
//!   system-ARCH        version, the files below with their SHA-256, and where
//!                      the packages for it are; signed like a package list
//!   ...-index.gz       every file of the system: mode, owner, size, SHA-256,
//!                      and in which archive its contents are
//!   archives           tar.gz of contents, named by SHA-256.  One has what is
//!                      new since the release before; so that is all an upgrade
//!                      from there has to fetch.
//!
//! An upgrade compares the index with the disk, fetches what it needs, and
//! then changes one file after the other: the old one is kept in STATE/old
//! and the new one is renamed into its place, so at any moment each file is
//! either the old or the new one.  STATE/changes lists them all.  After a
//! power cut the next start does the same again, and skips what is done.
//! What is there is always judged by its contents, as the file system has no
//! journal.  The kernel comes last.  Packages follow at the first start of
//! the new system, before anyone can log in, from downloads made before.
//!
//! The old kernel stays in the boot menu.  Started from there ("Go back to"),
//! the system puts all old files back.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::{chown, symlink, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub use crate::journal::sync as sync_all;
use crate::journal::sync;
use crate::repo;

pub const HOOK: &str = include_str!("../rc/mpkg_system");
/// Written to disk at once, before the files get their names.
const BATCH: u64 = 8 << 20;

type Res<T> = Result<T, String>;

fn err(p: &Path) -> impl Fn(io::Error) -> String + '_ {
    move |e| format!("{}: {}", p.display(), e)
}

/// A path in the lists: below the root, no way out of it.
fn inside(p: &str) -> bool {
    !p.is_empty()
        && !p.contains(|c: char| c.is_whitespace() || c.is_control())
        && p.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

fn is_sha(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

// ---- what a release has ----------------------------------------------

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Blob {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Release {
    pub id: String,
    pub name: String,
    pub version: String,
    pub arch: String,
    /// the oldest version that can be upgraded to this one
    pub from: String,
    pub packages: String,
    pub index: Blob,
    pub archives: Vec<Blob>,
}

impl Release {
    pub fn parse(t: &str) -> Res<Release> {
        let bad = |l: &str| format!("the system's description: {:?}", l);
        let mut r = Release::default();
        let mut lines = t.lines();
        if lines.next() != Some("mpkg system 1") {
            return Err("the system's description has a format this mpkg does not know: \
                        upgrade mpkg first".into());
        }
        let blob = |v: &str| -> Option<Blob> {
            let f: Vec<&str> = v.split(' ').collect();
            let [name, size, sha] = f[..] else { return None };
            (inside(name) && !name.contains('/') && is_sha(sha)).then_some(Blob {
                name: name.into(),
                size: size.parse().ok()?,
                sha256: sha.into(),
            })
        };
        for l in lines {
            let (k, v) = l.split_once(' ').ok_or_else(|| bad(l))?;
            match k {
                "id" => r.id = v.into(),
                "name" => r.name = v.into(),
                "version" if inside(v) && !v.contains('/') => r.version = v.into(),
                "arch" => r.arch = v.into(),
                "from" => r.from = v.into(),
                "packages" => r.packages = v.into(),
                "index" => r.index = blob(v).ok_or_else(|| bad(l))?,
                "archive" => r.archives.push(blob(v).ok_or_else(|| bad(l))?),
                _ => return Err(bad(l)),
            }
        }
        if r.version.is_empty() || r.index.name.is_empty() || r.archives.is_empty() {
            return Err("the system's description is incomplete".into());
        }
        Ok(r)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Meta {
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
}

/// Whose a file is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Class {
    /// the system's: always replaced
    System,
    /// the system's, but text that someone may have changed (/etc/rc): their
    /// version is kept in /etc/saved
    Text,
    /// the user's: replaced only if it is as we delivered it
    Config,
}

#[derive(Debug, Clone, PartialEq)]
pub enum New {
    Dir(Meta),
    File { meta: Meta, size: u64, sha: String, archive: usize },
    Link(String),
    /// another name of a file: its path, and what it contains
    Hard(String, String),
    Gone,
}

#[derive(Debug, Default)]
pub struct Index {
    pub nodes: Vec<(String, New, Class)>,
    pub gone: Vec<String>,
    /// what earlier releases had under this name
    pub known: BTreeMap<String, BTreeSet<String>>,
    pub users: Vec<String>,
    pub groups: Vec<String>,
}

fn meta(f: &[&str]) -> Option<Meta> {
    Some(Meta {
        mode: u32::from_str_radix(f[0], 8).ok()? & 0o7777,
        uid: f[1].parse().ok()?,
        gid: f[2].parse().ok()?,
    })
}

impl Index {
    /// `has`: is this set installed?  What belongs to another one is left out.
    pub fn parse(t: &str, has: impl Fn(&str) -> bool) -> Res<Index> {
        let mut x = Index::default();
        let mut lines = t.lines();
        if lines.next() != Some("mpkg system index 1") {
            return Err("the list of files has a format this mpkg does not know".into());
        }
        let (mut wanted, mut end) = (true, false);
        let mut shas: BTreeMap<&str, &str> = BTreeMap::new();
        for l in lines {
            let bad = || format!("the list of files: {:?}", l);
            let (k, v) = l.split_once(' ').unwrap_or((l, ""));
            let f: Vec<&str> = v.split(' ').collect();
            let path = f[f.len() - 1];
            match k {
                "end" => end = true,
                "set" => wanted = v.is_empty() || has(v),
                "user" => x.users.push(v.into()),
                "group" => x.groups.push(v.into()),
                _ if !inside(path) => return Err(bad()),
                "gone" => x.gone.push(path.into()),
                "known" if f.len() == 2 && is_sha(f[0]) => {
                    x.known.entry(path.into()).or_default().insert(f[0].into());
                }
                _ if !wanted => {}
                "dir" if f.len() == 4 => {
                    x.nodes.push((path.into(), New::Dir(meta(&f).ok_or_else(bad)?), Class::System))
                }
                "file" | "text" | "config" if f.len() == 7 && is_sha(f[4]) => {
                    shas.insert(path, f[4]);
                    x.nodes.push((
                        path.into(),
                        New::File {
                            meta: meta(&f).ok_or_else(bad)?,
                            size: f[3].parse().map_err(|_| bad())?,
                            sha: f[4].into(),
                            archive: f[5].parse().map_err(|_| bad())?,
                        },
                        match k {
                            "file" => Class::System,
                            "text" => Class::Text,
                            _ => Class::Config,
                        },
                    ));
                }
                "link" if f.len() == 2 => x.nodes.push((path.into(), New::Link(f[0].into()), Class::System)),
                "hard" if f.len() == 2 => {
                    let sha = shas.get(f[0]).ok_or_else(bad)?;
                    x.nodes.push((path.into(), New::Hard(f[0].into(), sha.to_string()), Class::System));
                }
                _ => return Err(bad()),
            }
        }
        if !end {
            return Err("the list of files is cut off".into());
        }
        Ok(x)
    }
}

// ---- what is there ---------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Old {
    Absent,
    Dir,
    File { meta: Meta, size: u64, sha: String },
    Link(String),
}

pub fn sha_of(p: &Path) -> io::Result<String> {
    let mut f = File::open(p)?;
    let mut h = Sha256::new();
    let mut b = vec![0u8; 128 << 10];
    loop {
        match f.read(&mut b)? {
            0 => return Ok(repo::hex(&h.finalize())),
            n => h.update(&b[..n]),
        }
    }
}

fn stat(p: &Path) -> Res<Option<fs::Metadata>> {
    match fs::symlink_metadata(p) {
        Ok(m) => Ok(Some(m)),
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(None),
        Err(e) => Err(err(p)(e)),
    }
}

/// What is at `p`; the contents are read only if the size is one of `sizes`
/// (none: always).
fn look(p: &Path) -> Res<Old> {
    let Some(m) = stat(p)? else { return Ok(Old::Absent) };
    Ok(if m.is_dir() {
        Old::Dir
    } else if m.is_symlink() {
        Old::Link(fs::read_link(p).map_err(err(p))?.to_string_lossy().into_owned())
    } else if m.is_file() {
        Old::File {
            meta: Meta { mode: m.mode() & 0o7777, uid: m.uid(), gid: m.gid() },
            size: m.size(),
            sha: sha_of(p).map_err(err(p))?,
        }
    } else {
        return Err(format!("{} is neither a file nor a directory", p.display()));
    })
}

fn has(p: &Path, size: u64, sha: &str) -> bool {
    fs::symlink_metadata(p).map(|m| m.is_file() && m.len() == size).unwrap_or(false)
        && sha_of(p).map(|s| s == sha).unwrap_or(false)
}

// ---- the changes -----------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub path: String,
    pub old: Old,
    pub new: New,
    /// the user's file: what they write into it later is kept, also by undo
    pub config: bool,
}

/// Where a changed file that is replaced goes.  Not beside it: everything in
/// /etc/rc.d is run, and everything in /etc/system.conf.d is read.
fn saved_as(path: &str) -> String {
    format!("etc/saved/{}", path.strip_prefix("etc/").unwrap_or(path))
}

/// Everything that differs, and notes for the user.
pub fn compare(root: &Path, x: &Index, notes: &mut Vec<String>) -> Res<Vec<Change>> {
    let mut out = Vec::new();
    let none = BTreeSet::new();
    for (path, new, class) in &x.nodes {
        let p = root.join(path);
        let old = look(&p)?;
        let known = x.known.get(path).unwrap_or(&none);
        let mut add = |path: String, old: Old, config| out.push(Change { path, old, new: new.clone(), config });
        match (new, &old) {
            (New::Dir(_), Old::Dir) => {}
            // the user may have moved a directory elsewhere
            (New::Dir(_), Old::Link(_)) if p.is_dir() => {}
            (New::Link(t), Old::Link(o)) if t == o => {}
            (New::Link(_), Old::Dir) => notes.push(format!("/{} is a directory here and stays one", path)),
            (New::Hard(_, sha), Old::File { sha: o, .. }) if sha == o => {}
            (New::File { .. } | New::Hard(..), Old::Dir) => {
                return Err(format!("/{} is a directory, but a file of the system goes there", path));
            }
            (New::File { meta, sha, .. }, Old::File { meta: m, sha: o, .. }) if sha == o => {
                // not what a file of the system should look like: set it right
                if *class == Class::System && meta != m {
                    add(path.clone(), old, false);
                }
            }
            (New::File { sha, .. }, Old::File { sha: o, .. }) if *class == Class::Config && !known.contains(o) => {
                // Changed by the user.  Worth a word only if ours is new.
                if !known.contains(sha) {
                    let beside = format!("{}.new", path);
                    let there = look(&root.join(&beside))?;
                    if !matches!(&there, Old::File { sha: s, .. } if s == sha) {
                        add(beside, there, false);
                    }
                    notes.push(format!("/{} was changed here and is kept; the new one is /{}.new", path, path));
                }
            }
            // removed by the user
            (New::File { .. }, Old::Absent) if *class == Class::Config && !known.is_empty() => {}
            _ => {
                if let (Class::Text, Old::File { sha: o, meta, size }) = (class, &old) {
                    if !known.contains(o) {
                        let to = saved_as(path);
                        notes.push(format!("/{} was changed here and is replaced; yours is /{}", path, to));
                        let mut dirs: Vec<&str> = to.match_indices('/').map(|(n, _)| &to[..n]).collect();
                        dirs.retain(|d| !out.iter().any(|c: &Change| c.path == *d));
                        for d in dirs {
                            if look(&root.join(d))? == Old::Absent {
                                let m = Meta { mode: 0o755, uid: 0, gid: 0 };
                                out.push(Change { path: d.into(), old: Old::Absent, new: New::Dir(m), config: false });
                            }
                        }
                        let there = look(&root.join(&to))?;
                        out.push(Change {
                            path: to,
                            old: there,
                            // (its contents are on this disk: no archive)
                            new: New::File { meta: *meta, size: *size, sha: o.clone(), archive: usize::MAX },
                            config: false,
                        });
                    }
                }
                out.push(Change { path: path.clone(), old, new: new.clone(), config: *class == Class::Config });
            }
        }
    }
    for path in &x.gone {
        let old = look(&root.join(path))?;
        if !matches!(old, Old::Absent) {
            out.push(Change { path: path.clone(), old, new: New::Gone, config: false });
        }
    }
    Ok(out)
}

/// The changes, as text and back.
pub fn write_changes(c: &[Change]) -> String {
    let m = |m: &Meta| format!("{:o} {} {}", m.mode, m.uid, m.gid);
    let mut t = String::from("mpkg system changes 1\n");
    for c in c {
        let old = match &c.old {
            Old::Absent => "-".into(),
            Old::Dir => "dir".into(),
            Old::File { meta, size, sha } => format!("file {} {} {}", m(meta), size, sha),
            Old::Link(l) => format!("link {}", l),
        };
        let new = match &c.new {
            New::Dir(n) => format!("dir {}", m(n)),
            New::File { meta, size, sha, archive } => {
                let a = if *archive == usize::MAX { "-".into() } else { archive.to_string() };
                format!("file {} {} {} {}", m(meta), size, sha, a)
            }
            New::Link(l) => format!("link {}", l),
            New::Hard(to, sha) => format!("hard {} {}", to, sha),
            New::Gone => "gone".into(),
        };
        t += &format!("{}\t{}\t{}\t{}\n", if c.config { "config" } else { "system" }, old, new, c.path);
    }
    t + "end\n"
}

pub fn parse_changes(t: &str) -> Option<Vec<Change>> {
    let mut l = t.lines();
    if l.next()? != "mpkg system changes 1" {
        return None;
    }
    let mut out = Vec::new();
    loop {
        let line = l.next()?;
        if line == "end" {
            return Some(out);
        }
        let f: Vec<&str> = line.split('\t').collect();
        let [config, old, new, path] = f[..] else { return None };
        let (o, n): (Vec<&str>, Vec<&str>) = (old.split(' ').collect(), new.split(' ').collect());
        if !inside(path) {
            return None;
        }
        out.push(Change {
            path: path.into(),
            config: config == "config",
            old: match (o[0], o.len()) {
                ("-", 1) => Old::Absent,
                ("dir", 1) => Old::Dir,
                ("file", 6) => Old::File { meta: meta(&o[1..])?, size: o[4].parse().ok()?, sha: o[5].into() },
                ("link", _) => Old::Link(old[5..].into()),
                _ => return None,
            },
            new: match (n[0], n.len()) {
                ("dir", 4) => New::Dir(meta(&n[1..])?),
                ("file", 7) => New::File {
                    meta: meta(&n[1..])?,
                    size: n[4].parse().ok()?,
                    sha: n[5].into(),
                    archive: if n[6] == "-" { usize::MAX } else { n[6].parse().ok()? },
                },
                ("link", 2) => New::Link(n[1].into()),
                ("hard", 3) if inside(n[1]) => New::Hard(n[1].into(), n[2].into()),
                ("gone", 1) => New::Gone,
                _ => return None,
            },
        });
    }
}

/// The archives that have something of this.
pub fn archives(c: &[Change]) -> BTreeSet<usize> {
    c.iter()
        .filter_map(|c| match (&c.new, &c.old) {
            // only its owner or mode is wrong
            (New::File { sha, .. }, Old::File { sha: o, .. }) if sha == o => None,
            (New::File { archive, .. }, _) if *archive != usize::MAX => Some(*archive),
            _ => None,
        })
        .collect()
}

pub fn same_disk(a: &Path, b: &Path) -> bool {
    device(a) == device(b)
}

/// The disk `p` is on, or will be.
fn device(p: &Path) -> Option<u64> {
    p.ancestors().find_map(|d| fs::metadata(d).ok()).map(|m| m.dev())
}

/// Bytes that are needed at most on the file system of `state` and on the
/// other one (/ is small), without the downloads.
pub fn space(root: &Path, state: &Path, c: &[Change]) -> (u64, u64) {
    let home = device(state);
    let (mut here, mut other, mut most) = (0u64, 0i64, 0u64);
    for c in c {
        let new = if let New::File { size, .. } = c.new { size + 4096 } else { 4096 };
        let old = if let Old::File { size, .. } = c.old { size } else { 0 };
        if device(&root.join(&c.path)) == home {
            here += new;
        } else {
            other += new as i64 - old as i64;
            here += old;
            most = most.max(new);
        }
    }
    (here, other.max(0) as u64 + BATCH + most)
}

// ---- making them -----------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    /// the files are being changed
    Switching,
    /// all is in place, and the computer was not restarted since
    Switched,
    /// the new system has run
    Done,
    /// the old files are being put back
    Undoing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub phase: Phase,
    pub name: String,
    pub from: String,
    pub to: String,
}

/// An upgrade of the system at `root`, with its records in `dir`.
pub struct Dir {
    pub root: PathBuf,
    pub dir: PathBuf,
}

/// A stop for tests: fail after so many steps.
#[cfg(test)]
thread_local!(static STEPS: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) });
fn step() -> Res<()> {
    #[cfg(test)]
    STEPS.with(|s| match s.get() {
        Some(0) => Err("stopped".to_string()),
        Some(n) => {
            s.set(Some(n - 1));
            Ok(())
        }
        None => Ok(()),
    })?;
    Ok(())
}

fn set_meta(p: &Path, m: &Meta) -> Res<()> {
    let is = fs::metadata(p).map_err(err(p))?;
    if is.uid() != m.uid || is.gid() != m.gid {
        match chown(p, Some(m.uid), Some(m.gid)) {
            Err(_) if cfg!(test) => {}
            r => r.map_err(err(p))?,
        }
    }
    // after chown(2), which clears the set-user-ID bit
    fs::set_permissions(p, fs::Permissions::from_mode(m.mode)).map_err(err(p))
}

fn remove(p: &Path) -> Res<()> {
    match fs::remove_file(p) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(err(p)(e)),
        _ => Ok(()),
    }
}

/// The same file under another name, or a copy if that is on another disk.
fn link_or_copy(from: &Path, to: &Path, m: &Meta) -> Res<()> {
    remove(to)?;
    if fs::hard_link(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to).map_err(err(to))?;
    set_meta(to, m)
}

/// `f` under another name too; no matter if there is no such file.
pub fn keep_as(f: &Path, to: &Path) -> Res<()> {
    let Some(m) = stat(f)? else { return Ok(()) };
    if m.is_symlink() {
        symlink(fs::read_link(f).map_err(err(f))?, to).map_err(err(to))
    } else if m.is_file() {
        link_or_copy(f, to, &Meta { mode: m.mode() & 0o7777, uid: m.uid(), gid: m.gid() })
    } else {
        Ok(())
    }
}

/// ... and back into its place.
pub fn put_back(kept: &Path, f: &Path) -> Res<()> {
    if let (Some(a), Some(b)) = (stat(kept)?, stat(f)?) {
        if (a.dev(), a.ino()) == (b.dev(), b.ino()) {
            return Ok(());
        }
    }
    if stat(kept)?.is_none() {
        return Ok(());
    }
    if let Some(d) = f.parent() {
        fs::create_dir_all(d).map_err(err(d))?;
    }
    let tmp = f.with_file_name(".mpkg.back");
    remove(&tmp)?;
    keep_as(kept, &tmp)?;
    fs::rename(&tmp, f).map_err(err(f))
}

/// Write `text` to `to`, with the owner and mode of `like`.
pub fn write_like(like: &Path, to: &Path, text: &str) -> Res<()> {
    let m = fs::metadata(like).map_err(err(like))?;
    remove(to)?;
    let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(to).map_err(err(to))?;
    f.write_all(text.as_bytes()).map_err(err(to))?;
    f.sync_all().map_err(err(to))?;
    set_meta(to, &Meta { mode: m.mode() & 0o7777, uid: m.uid(), gid: m.gid() })?;
    sync();
    Ok(())
}

impl Dir {
    fn saved(&self, i: usize) -> PathBuf {
        self.dir.join("old").join(i.to_string())
    }

    /// The name a file has until it is complete.
    fn temp(&self, c: &[Change], i: usize) -> PathBuf {
        self.root.join(&c[i].path).with_file_name(format!(".mpkg.{}", i))
    }

    /// Replace a file of ours as a whole.
    pub fn put(&self, name: &str, text: &str) -> Res<()> {
        let (f, tmp) = (self.dir.join(name), self.dir.join(format!("{}.tmp", name)));
        let mut o = File::create(&tmp).map_err(err(&tmp))?;
        o.write_all(text.as_bytes()).map_err(err(&tmp))?;
        o.sync_all().map_err(err(&tmp))?;
        sync();
        fs::rename(&tmp, &f).map_err(err(&f))?;
        sync();
        Ok(())
    }

    pub fn state(&self) -> Res<Option<State>> {
        let f = self.dir.join("state");
        let t = match fs::read_to_string(&f) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            r => r.map_err(err(&f))?,
        };
        let l: Vec<&str> = t.lines().collect();
        let [phase, name, from, to, "end"] = l[..] else {
            return Err(format!("{} is damaged", f.display()));
        };
        let phase = match phase {
            "switching" => Phase::Switching,
            "switched" => Phase::Switched,
            "done" => Phase::Done,
            "undoing" => Phase::Undoing,
            _ => return Err(format!("{} is damaged", f.display())),
        };
        Ok(Some(State { phase, name: name.into(), from: from.into(), to: to.into() }))
    }

    pub fn set_state(&self, s: &State) -> Res<()> {
        let phase = match s.phase {
            Phase::Switching => "switching",
            Phase::Switched => "switched",
            Phase::Done => "done",
            Phase::Undoing => "undoing",
        };
        self.put("state", &format!("{}\n{}\n{}\n{}\nend\n", phase, s.name, s.from, s.to))
    }

    pub fn changes(&self) -> Res<Vec<Change>> {
        let f = self.dir.join("changes");
        parse_changes(&fs::read_to_string(&f).map_err(err(&f))?).ok_or_else(|| format!("{} is damaged", f.display()))
    }

    /// Make the changes; `tgz`: where archive N is.  Can be called again after
    /// it was stopped anywhere.
    pub fn switch(&self, c: &[Change], tgz: impl Fn(usize) -> PathBuf) -> Res<()> {
        for i in 0..c.len() {
            remove(&self.temp(c, i))?;
        }
        // 1. the old files, before any of them is replaced
        let old = self.dir.join("old");
        fs::create_dir_all(&old).map_err(err(&old))?;
        for (i, c) in c.iter().enumerate() {
            if let Old::File { meta, size, sha } = &c.old {
                let (p, s) = (self.root.join(&c.path), self.saved(i));
                if !has(&s, *size, sha) {
                    if !has(&p, *size, sha) {
                        // replaced, and the old one lost: nothing to go back to
                        continue;
                    }
                    step()?;
                    link_or_copy(&p, &s, meta)?;
                }
            }
        }
        sync();
        // 2. directories
        for c in c {
            if let New::Dir(m) = &c.new {
                let p = self.root.join(&c.path);
                if !p.is_dir() {
                    step()?;
                    remove(&p)?;
                    fs::create_dir_all(&p).map_err(err(&p))?;
                    set_meta(&p, m)?;
                }
            }
        }
        // 3. files: who wants which contents
        let mut want: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let mut from: BTreeSet<usize> = BTreeSet::new();
        let mut ready: Vec<usize> = Vec::new();
        let mut bytes = 0;
        for (i, x) in c.iter().enumerate() {
            let New::File { meta, size, sha, archive } = &x.new else { continue };
            let p = self.root.join(&x.path);
            if has(&p, *size, sha) {
                set_meta(&p, meta)?;
            } else if *archive == usize::MAX {
                // in /etc/saved: from the file it is a copy of, or what was that
                let j = (i + 1..c.len()).find(|&j| saved_as(&c[j].path) == x.path);
                let src = j
                    .map(|j| [self.root.join(&c[j].path), self.saved(j)])
                    .and_then(|s| s.into_iter().find(|s| has(s, *size, sha)))
                    .ok_or_else(|| format!("/{}: nothing to make it from", x.path))?;
                step()?;
                let t = self.temp(c, i);
                fs::copy(&src, &t).map_err(err(&t))?;
                set_meta(&t, meta)?;
                ready.push(i);
            } else {
                want.entry(sha).or_default().push(i);
                from.insert(*archive);
            }
        }
        self.name(c, &mut ready)?;
        for a in from {
            let f = tgz(a);
            unpack(File::open(&f).map_err(err(&f))?, |sha, size, data| {
                let Some(w) = want.remove(sha) else { return Ok(()) };
                let first = self.temp(c, w[0]);
                step()?;
                let mut o = File::create(&first).map_err(err(&first))?;
                let mut h = Sha256::new();
                let mut b = vec![0u8; 128 << 10];
                loop {
                    let n = data.read(&mut b).map_err(err(&f))?;
                    if n == 0 {
                        break;
                    }
                    h.update(&b[..n]);
                    o.write_all(&b[..n]).map_err(err(&first))?;
                }
                drop(o);
                if repo::hex(&h.finalize()) != sha {
                    return Err(format!("{}: {} is damaged", f.display(), sha));
                }
                for &i in &w {
                    let t = self.temp(c, i);
                    if t != first {
                        fs::copy(&first, &t).map_err(err(&t))?;
                    }
                }
                for &i in &w {
                    if let New::File { meta, .. } = &c[i].new {
                        set_meta(&self.temp(c, i), meta)?;
                    }
                    ready.push(i);
                    bytes += size;
                }
                if bytes >= BATCH {
                    bytes = 0;
                    self.name(c, &mut ready)?;
                }
                Ok(())
            })?;
        }
        self.name(c, &mut ready)?;
        if let Some(w) = want.values().next() {
            return Err(format!("/{} is not in the downloads", c[w[0]].path));
        }
        // 4. other names, and what is gone
        for (i, x) in c.iter().enumerate() {
            let (p, t) = (self.root.join(&x.path), self.temp(c, i));
            match &x.new {
                New::Link(to) if fs::read_link(&p).ok().as_deref() != Some(Path::new(to)) => {
                    step()?;
                    symlink(to, &t).map_err(err(&t))?;
                    fs::rename(&t, &p).map_err(err(&p))?;
                }
                New::Hard(to, _) => {
                    let to = self.root.join(to);
                    let id = |p: &Path| fs::symlink_metadata(p).ok().map(|m| (m.dev(), m.ino()));
                    if id(&p) != id(&to) {
                        step()?;
                        fs::hard_link(&to, &t).map_err(err(&t))?;
                        fs::rename(&t, &p).map_err(err(&p))?;
                    }
                }
                New::Gone => {
                    step()?;
                    if x.old == Old::Dir {
                        // only if nothing of someone else is in it
                        let _ = fs::remove_dir(&p);
                    } else if !p.is_dir() {
                        remove(&p)?;
                    }
                }
                _ => {}
            }
        }
        sync();
        // 5. and is it all there?
        for c in c {
            let p = self.root.join(&c.path);
            let good = match &c.new {
                New::File { size, sha, .. } => has(&p, *size, sha),
                New::Hard(_, sha) => sha_of(&p).ok().as_ref() == Some(sha),
                New::Link(to) => fs::read_link(&p).ok().as_deref() == Some(Path::new(to)),
                New::Dir(_) => p.is_dir(),
                New::Gone => c.old == Old::Dir || stat(&p)?.is_none(),
            };
            if !good {
                return Err(format!("/{} is not as it should be", c.path));
            }
        }
        Ok(())
    }

    /// The complete files get their names.
    fn name(&self, c: &[Change], ready: &mut Vec<usize>) -> Res<()> {
        if ready.is_empty() {
            return Ok(());
        }
        sync();
        for i in ready.drain(..) {
            step()?;
            let p = self.root.join(&c[i].path);
            fs::rename(self.temp(c, i), &p).map_err(err(&p))?;
        }
        sync();
        Ok(())
    }

    /// Is every old file still there to go back to?
    pub fn can_undo(&self, c: &[Change]) -> Res<()> {
        for (i, c) in c.iter().enumerate() {
            if let Old::File { size, sha, .. } = &c.old {
                if !has(&self.saved(i), *size, sha) && !has(&self.root.join(&c.path), *size, sha) {
                    return Err(format!("the old /{} is not there any more", c.path));
                }
            }
        }
        Ok(())
    }

    /// Put the old files back.  Can be called again after it was stopped.
    pub fn undo(&self, c: &[Change], notes: &mut Vec<String>) -> Res<()> {
        for i in 0..c.len() {
            remove(&self.temp(c, i))?;
        }
        let mut ready = Vec::new();
        let mut bytes = 0;
        for (i, x) in c.iter().enumerate() {
            let (p, t) = (self.root.join(&x.path), self.temp(c, i));
            // what the user has written since stays
            if let (true, New::File { size, sha, .. }) = (x.config, &x.new) {
                let was = matches!(&x.old, Old::File { size, sha, .. } if has(&p, *size, sha));
                if !was && !has(&p, *size, sha) {
                    notes.push(format!("/{} was changed since and is kept", x.path));
                    continue;
                }
            }
            match &x.old {
                Old::File { meta, size, sha } => {
                    if has(&p, *size, sha) {
                        set_meta(&p, meta)?;
                        continue;
                    }
                    step()?;
                    if let Some(d) = p.parent() {
                        fs::create_dir_all(d).map_err(err(d))?;
                    }
                    link_or_copy(&self.saved(i), &t, meta)?;
                    ready.push(i);
                    bytes += size;
                    if bytes >= BATCH {
                        bytes = 0;
                        self.name(c, &mut ready)?;
                    }
                }
                Old::Link(to) if fs::read_link(&p).ok().as_deref() != Some(Path::new(to)) => {
                    step()?;
                    symlink(to, &t).map_err(err(&t))?;
                    fs::rename(&t, &p).map_err(err(&p))?;
                }
                Old::Dir => {
                    if !p.is_dir() {
                        step()?;
                        remove(&p)?;
                        fs::create_dir_all(&p).map_err(err(&p))?;
                    }
                }
                _ => {}
            }
        }
        self.name(c, &mut ready)?;
        // the directories last, from the inside out
        for x in c.iter().rev().filter(|x| x.old == Old::Absent) {
            step()?;
            let p = self.root.join(&x.path);
            if p.is_dir() && !p.is_symlink() {
                let _ = fs::remove_dir(&p);
            } else if !x.config || matches!(&x.new, New::File { size, sha, .. } if has(&p, *size, sha)) {
                remove(&p)?;
            }
        }
        sync();
        Ok(())
    }

    // ---- the kernel --------------------------------------------------

    fn kernels(&self) -> PathBuf {
        self.root.join("boot/minix")
    }

    /// The directory the boot menu's entry for the newest system uses.
    fn latest(&self) -> PathBuf {
        let b = self.root.join("boot");
        fs::read_link(b.join("minix_latest")).map(|l| b.join(l)).unwrap_or_else(|_| b.join("minix_default"))
    }

    /// Make `to` a copy of `from`, one complete file after the other.
    fn copy_kernel(&self, from: &Path, to: &Path) -> Res<()> {
        fs::create_dir_all(to).map_err(err(to))?;
        let list = |d: &Path| -> Res<BTreeSet<std::ffi::OsString>> {
            fs::read_dir(d).map_err(err(d))?.map(|e| e.map(|e| e.file_name()).map_err(err(d))).collect()
        };
        let names = list(from)?;
        if !names.iter().any(|n| n == "kernel") {
            return Err(format!("{} has no kernel", from.display()));
        }
        for n in &names {
            let (f, t, tmp) = (from.join(n), to.join(n), to.join(".mpkg"));
            if sha_of(&f).ok() == sha_of(&t).ok() && t.is_file() {
                continue;
            }
            step()?;
            fs::copy(&f, &tmp).map_err(err(&tmp))?;
            sync();
            fs::rename(&tmp, &t).map_err(err(&t))?;
        }
        for n in list(to)?.difference(&names) {
            remove(&to.join(n))?;
        }
        sync();
        Ok(())
    }

    fn point_latest(&self, to: &str) -> Res<()> {
        let b = self.root.join("boot");
        let (l, tmp) = (b.join("minix_latest"), b.join(".mpkg_latest"));
        if fs::read_link(&l).ok().as_deref() == Some(Path::new(to)) {
            return Ok(());
        }
        step()?;
        remove(&tmp)?;
        symlink(to, &tmp).map_err(err(&tmp))?;
        fs::rename(&tmp, &l).map_err(err(&l))?;
        sync();
        Ok(())
    }

    /// Before anything is changed, and not again after an interruption: the
    /// running kernel gets a place of its own.
    pub fn keep_kernel(&self, s: &State) -> Res<()> {
        if !self.root.join("boot").is_dir() {
            return Ok(());
        }
        let own = self.kernels().join(&s.from);
        let from = if own.join("kernel").is_file() { own } else { self.latest() };
        self.copy_kernel(&from, &self.root.join("boot/minix_previous"))
    }

    const ENTRY: &'static str = "/boot/minix_previous/kernel";

    /// The line for the boot menu, in /etc/boot.cfg.local.
    fn menu(&self, s: Option<&State>) -> Res<()> {
        let f = self.root.join("etc/boot.cfg.local");
        let have = fs::read_to_string(&f).unwrap_or_default();
        let mut t: String = have.lines().filter(|l| !l.contains(Self::ENTRY)).map(|l| format!("{}\n", l)).collect();
        if let Some(s) = s {
            t += &format!(
                "menu=Go back to {} {}:load_mods /boot/minix_previous/mod*;multiboot {} \
                 rootdevname=$rootdevname $args mpkg_undo=1\n",
                s.name, s.from, Self::ENTRY
            );
        }
        if t == have {
            return Ok(());
        }
        if t.is_empty() {
            return remove(&f);
        }
        let tmp = f.with_extension("mpkg");
        fs::write(&tmp, t).map_err(err(&tmp))?;
        sync();
        fs::rename(&tmp, &f).map_err(err(&f))
    }

    /// The next start is the new system.
    pub fn new_kernel(&self, s: &State) -> Res<()> {
        let to = self.kernels().join(&s.to);
        self.point_latest(&format!("minix/{}", s.to))?;
        // the first entry of the menu, and any other one of the old version
        self.copy_kernel(&to, &self.root.join("boot/minix_default"))?;
        let _ = fs::remove_dir_all(self.kernels().join(&s.from));
        step()?;
        self.menu(Some(s))
    }

    /// The next start is the old system.
    pub fn old_kernel(&self, s: &State) -> Res<()> {
        let prev = self.root.join("boot/minix_previous");
        if prev.join("kernel").is_file() {
            // (latest may be default, which is not complete for a while)
            self.point_latest("minix_previous")?;
            self.copy_kernel(&prev, &self.root.join("boot/minix_default"))?;
        }
        self.point_latest("minix_default")?;
        let _ = fs::remove_dir_all(self.kernels().join(&s.to));
        self.menu(None)?;
        let _ = fs::remove_dir_all(&prev);
        Ok(())
    }

    /// Nothing to go back to any more.
    pub fn forget(&self) -> Res<()> {
        self.menu(None)?;
        let _ = fs::remove_dir_all(self.root.join("boot/minix_previous"));
        self.end()
    }

    /// No upgrade is under way or can be undone.
    pub fn end(&self) -> Res<()> {
        remove(&self.dir.join("state"))?;
        sync();
        match fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(err(&self.dir)(e)),
            _ => {}
        }
        remove(&self.root.join("etc/rc.d/mpkg_system"))?;
        sync();
        Ok(())
    }

    /// The script that goes on at the next start, and a copy of this program
    /// for it.
    pub fn hook(&self) -> Res<()> {
        let me = std::env::current_exe().map_err(|e| format!("this program: {}", e))?;
        let (copy, tmp) = (self.dir.join("mpkg"), self.dir.join("mpkg.tmp"));
        if fs::canonicalize(&me).ok() != fs::canonicalize(&copy).ok() {
            fs::copy(&me, &tmp).map_err(err(&tmp))?;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)).map_err(err(&tmp))?;
            sync();
            fs::rename(&tmp, &copy).map_err(err(&copy))?;
        }
        let h = self.root.join("etc/rc.d/mpkg_system");
        let tmp = self.root.join("etc/rc.d/.mpkg_system");
        fs::write(&tmp, HOOK).map_err(err(&tmp))?;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o555)).map_err(err(&tmp))?;
        sync();
        fs::rename(&tmp, &h).map_err(err(&h))?;
        sync();
        Ok(())
    }
}

/// The accounts of the system that /etc/master.passwd or /etc/group does not
/// have: its new contents, or None if there are all.  No account is made if
/// its number has another name here.
pub fn add_accounts(have: &str, want: &[String], added: &mut Vec<String>) -> Option<String> {
    let field = |l: &str, n: usize| l.split(':').nth(n).unwrap_or("").to_string();
    let names: BTreeSet<String> = have.lines().map(|l| field(l, 0)).collect();
    let ids: BTreeSet<String> = have.lines().map(|l| field(l, 2)).collect();
    let mut t = have.to_string();
    if !t.is_empty() && !t.ends_with('\n') {
        t.push('\n');
    }
    let n = added.len();
    for l in want.iter().filter(|l| !names.contains(&field(l, 0)) && !ids.contains(&field(l, 2))) {
        t += &format!("{}\n", l);
        added.push(field(l, 0));
    }
    (added.len() > n).then_some(t)
}

/// Go through an archive: for each file its name, size and contents.
fn unpack(tgz: impl Read, mut file: impl FnMut(&str, u64, &mut dyn Read) -> Res<()>) -> Res<()> {
    let mut z = flate2::read::GzDecoder::new(io::BufReader::with_capacity(128 << 10, tgz));
    let e = |e: io::Error| format!("archive: {}", e);
    loop {
        let mut h = [0u8; 512];
        z.read_exact(&mut h).map_err(e)?;
        if h[0] == 0 {
            return Ok(());
        }
        let text = |b: &[u8]| String::from_utf8_lossy(b).trim_matches(['\0', ' ']).to_string();
        let (name, size) = (text(&h[..100]), u64::from_str_radix(&text(&h[124..136]), 8).map_err(|_| "archive: damaged")?);
        let mut data = (&mut z).take(size);
        file(&name, size, &mut data)?;
        // what it did not read, and the padding
        let rest = data.limit() + (size.div_ceil(512) * 512 - size);
        io::copy(&mut (&mut z).take(rest), &mut io::sink()).map_err(e)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Meta = Meta { mode: 0o644, uid: 0, gid: 0 };

    fn sha(t: &str) -> String {
        repo::sha256_hex(t.as_bytes())
    }

    fn archive(p: &Path, contents: &[&str]) {
        let mut tar = Vec::new();
        for c in contents {
            let mut h = [0u8; 512];
            h[..64].copy_from_slice(sha(c).as_bytes());
            h[124..135].copy_from_slice(format!("{:011o}", c.len()).as_bytes());
            tar.extend(h);
            tar.extend(c.as_bytes());
            tar.resize(tar.len().div_ceil(512) * 512, 0);
        }
        tar.extend([0u8; 1024]);
        let mut z = flate2::write::GzEncoder::new(File::create(p).unwrap(), flate2::Compression::fast());
        z.write_all(&tar).unwrap();
        z.finish().unwrap();
    }

    /// Every path below `root` with its contents.
    fn tree(root: &Path) -> BTreeMap<String, String> {
        fn walk(root: &Path, d: &Path, out: &mut BTreeMap<String, String>) {
            for e in fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                let n = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                match look(&p).unwrap() {
                    Old::Dir => {
                        out.insert(n, "dir".into());
                        walk(root, &p, out);
                    }
                    Old::Link(l) => drop(out.insert(n, format!("-> {}", l))),
                    Old::File { meta, .. } => {
                        let t = fs::read_to_string(&p).unwrap();
                        out.insert(n, format!("{:o} {}", meta.mode, t));
                    }
                    Old::Absent => unreachable!(),
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(root, root, &mut out);
        out
    }

    fn setup(name: &str) -> (Dir, Index, PathBuf) {
        let t = std::env::temp_dir().join(format!("mpkg-test-system-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let root = t.join("root");
        for d in ["bin", "etc/rc.d", "lib/old", "boot/minix/1", "boot/minix_default", "moved"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        for (f, c) in [
            ("bin/a", "a1"),
            ("bin/b", "b1"),
            ("bin/same", "same"),
            ("lib/old/x", "x1"),
            ("etc/plain", "plain1"),
            ("etc/mine", "changed"),
            ("etc/quiet", "changed too"),
            ("etc/rc", "my rc"),
            ("boot/minix/1/kernel", "k1"),
            ("boot/minix/1/mod9", "m1"),
            ("boot/minix_default/kernel", "k1"),
            ("boot/minix_default/mod9", "m1"),
        ] {
            fs::write(root.join(f), c).unwrap();
            fs::set_permissions(root.join(f), fs::Permissions::from_mode(0o644)).unwrap();
        }
        fs::hard_link(root.join("bin/a"), root.join("bin/a2")).unwrap();
        symlink("a", root.join("bin/l")).unwrap();
        symlink("moved", root.join("share")).unwrap();
        symlink("minix_default", root.join("boot/minix_latest")).unwrap();
        let mut x = String::from("mpkg system index 1\n");
        let me = fs::metadata(&root).unwrap();
        let f = |k: &str, p: &str, c: &str| {
            format!("{} 644 {} {} {} {} 0 {}\n", k, me.uid(), me.gid(), c.len(), sha(c), p)
        };
        x += "dir 755 0 0 bin\ndir 755 0 0 share\ndir 755 0 0 new\ndir 755 0 0 new/deep\ndir 755 0 0 boot/minix/2\n";
        x += &f("file", "bin/a", "a2");
        x += "hard bin/a bin/a2\nhard bin/a bin/a3\nlink b bin/l\nlink a bin/l2\n";
        x += &f("file", "bin/b", "b2");
        x += &f("file", "bin/c", "b2"); // the same contents twice
        x += &f("file", "bin/same", "same");
        x += &f("file", "new/deep/y", "y");
        x += &f("config", "etc/plain", "plain2");
        x += &f("config", "etc/mine", "mine2");
        x += &f("config", "etc/quiet", "quiet1");
        x += &f("config", "etc/removed", "removed2");
        x += &f("config", "etc/fresh", "fresh");
        x += &f("text", "etc/rc", "rc2");
        x += &f("file", "boot/minix/2/kernel", "k2");
        x += &format!("known {} etc/plain\nknown {} etc/mine\nknown {} etc/quiet\n", sha("plain1"), sha("mine1"), sha("quiet1"));
        x += &format!("known {} etc/removed\nknown {} etc/rc\n", sha("removed1"), sha("rc1"));
        x += "gone lib/old/x\ngone lib/old\ngone lib/never\n";
        x += "set games\n";
        x += &f("file", "bin/game", "game");
        x += "end\n";
        archive(&t.join("0.tgz"), &["unused", "a2", "b2", "y", "plain2", "mine2", "fresh", "rc2", "k2"]);
        let x = Index::parse(&x, |s| s != "games").unwrap();
        (Dir { root, dir: t.join("state") }, x, t)
    }

    #[test]
    fn lists() {
        let (d, x, t) = setup("lists");
        let mut notes = Vec::new();
        let c = compare(&d.root, &x, &mut notes).unwrap();
        assert_eq!(parse_changes(&write_changes(&c)).unwrap(), c);
        let text = write_changes(&c);
        for n in (0..text.len() - 1).step_by(7) {
            assert!(parse_changes(&text[..n]).is_none());
        }
        assert!(parse_changes(&text.replace("new/deep", "new/../../deep")).is_none());
        let paths: Vec<&str> = c.iter().map(|c| c.path.as_str()).collect();
        for p in ["bin/same", "share", "bin", "etc/mine", "etc/quiet", "etc/removed", "bin/game", "lib/never"] {
            assert!(!paths.contains(&p), "{}", p);
        }
        assert_eq!(notes.len(), 2, "{:?}", notes);
        assert!(compare(&d.root, &Index::parse("mpkg system index 1\nend\n", |_| true).unwrap(), &mut notes).unwrap().is_empty());
        for bad in ["dir 755 0 0 ../x\nend\n", "dir 755 0 0 /x\nend\n", "what 1 x\nend\n", "dir 755 0 0 x\n", "hard no x\nend\n"] {
            assert!(Index::parse(&format!("mpkg system index 1\n{}", bad), |_| true).is_err(), "{}", bad);
        }
        // a directory in a file's place: nothing is begun
        fs::remove_file(d.root.join("bin/b")).unwrap();
        fs::create_dir(d.root.join("bin/b")).unwrap();
        assert!(compare(&d.root, &x, &mut notes).is_err());
        fs::remove_dir_all(t).unwrap();
    }

    fn all(d: &Dir, c: &[Change], t: &Path, s: &State) -> Res<()> {
        // as the command does: only before the state is written
        if d.state()?.is_none() {
            d.keep_kernel(s)?;
            d.set_state(s)?;
        }
        d.switch(c, |n| t.join(format!("{}.tgz", n)))?;
        d.new_kernel(s)
    }

    /// Complete after any interruption, and back again after any too.
    #[test]
    fn interrupted() {
        let s = State { phase: Phase::Switching, name: "Test".into(), from: "1".into(), to: "2".into() };
        let (d, x, t) = setup("whole");
        let before = tree(&d.root);
        let mut notes = Vec::new();
        let c = compare(&d.root, &x, &mut notes).unwrap();
        fs::create_dir_all(&d.dir).unwrap();
        STEPS.set(Some(1000));
        all(&d, &c, &t, &s).unwrap();
        assert_eq!(d.state().unwrap().unwrap(), s);
        let steps = 1000 - STEPS.replace(None).unwrap();
        let after = tree(&d.root);
        let is = |p: &str, w: &str| assert_eq!(after.get(p).map(|s| s.as_str()), Some(w), "{}", p);
        for (p, w) in [
            ("bin/a", "644 a2"), ("bin/a2", "644 a2"), ("bin/a3", "644 a2"), ("bin/b", "644 b2"), ("bin/c", "644 b2"),
            ("bin/l", "-> b"), ("bin/l2", "-> a"), ("share", "-> moved"), ("new/deep/y", "644 y"),
            ("etc/plain", "644 plain2"), ("etc/mine", "644 changed"), ("etc/mine.new", "644 mine2"),
            ("etc/quiet", "644 changed too"), ("etc/fresh", "644 fresh"), ("etc/rc", "644 rc2"),
            ("etc/saved/rc", "644 my rc"), ("boot/minix_latest", "-> minix/2"), ("boot/minix_default/kernel", "644 k2"),
            ("boot/minix_previous/kernel", "644 k1"), ("boot/minix_previous/mod9", "644 m1"),
        ] {
            is(p, w);
        }
        for p in ["lib/old", "etc/quiet.new", "etc/removed", "boot/minix/1", "boot/minix_default/mod9"] {
            assert!(!after.contains_key(p), "{}", p);
        }
        assert!(after["etc/boot.cfg.local"].contains("Go back to Test 1:"));
        d.can_undo(&c).unwrap();
        // a file the user changed since is theirs
        fs::write(d.root.join("etc/plain"), "later").unwrap();
        d.undo(&c, &mut notes).unwrap();
        d.old_kernel(&s).unwrap();
        let back = tree(&d.root);
        assert_eq!(back["etc/plain"], "644 later");
        let strip = |mut m: BTreeMap<String, String>| {
            m.retain(|p, _| p != "etc/plain" && !p.starts_with("boot/minix/"));
            m
        };
        assert_eq!(strip(back), strip(before.clone()));
        fs::remove_dir_all(&t).unwrap();

        assert!(steps > 30, "{}", steps);
        for n in 0..steps {
            let (d, x, t) = setup("cut");
            let c = compare(&d.root, &x, &mut notes).unwrap();
            fs::create_dir_all(&d.dir).unwrap();
            STEPS.set(Some(n));
            assert_eq!(all(&d, &c, &t, &s).unwrap_err(), "stopped");
            // something to start at any moment
            let k = fs::read_to_string(d.root.join("boot/minix_latest/kernel")).unwrap();
            assert!(k == "k1" || k == "k2");
            // stopped once more on the way
            STEPS.set(Some(n / 2));
            let _ = all(&d, &c, &t, &s);
            STEPS.set(None);
            all(&d, &c, &t, &s).unwrap();
            assert_eq!(tree(&d.root), after, "stopped at {}", n);
            d.can_undo(&c).unwrap();
            for m in [n, n / 3] {
                STEPS.set(Some(m));
                let _ = d.undo(&c, &mut notes).and_then(|_| d.old_kernel(&s));
            }
            STEPS.set(None);
            d.undo(&c, &mut notes).unwrap();
            d.old_kernel(&s).unwrap();
            let keep = |mut m: BTreeMap<String, String>| {
                m.retain(|p, _| !p.starts_with("boot/minix/"));
                m
            };
            assert_eq!(keep(tree(&d.root)), keep(before.clone()), "undo stopped at {}", n);
            fs::remove_dir_all(t).unwrap();
        }
    }

    /// Undo after an upgrade that never was completed.
    #[test]
    fn given_up() {
        let s = State { phase: Phase::Switching, name: "Test".into(), from: "1".into(), to: "2".into() };
        for n in 0..40 {
            let (d, x, t) = setup("given-up");
            let before = tree(&d.root);
            let c = compare(&d.root, &x, &mut Vec::new()).unwrap();
            fs::create_dir_all(&d.dir).unwrap();
            STEPS.set(Some(n));
            let _ = all(&d, &c, &t, &s);
            STEPS.set(None);
            if d.state().unwrap().is_none() {
                continue; // nothing but the copy of the kernel was made
            }
            d.undo(&c, &mut Vec::new()).unwrap();
            d.old_kernel(&s).unwrap();
            let keep = |mut m: BTreeMap<String, String>| {
                m.retain(|p, _| !p.starts_with("boot/minix/"));
                m
            };
            assert_eq!(keep(tree(&d.root)), keep(before), "{}", n);
            fs::remove_dir_all(t).unwrap();
        }
    }

    #[test]
    fn damaged_archive() {
        let (d, x, t) = setup("damaged");
        let c = compare(&d.root, &x, &mut Vec::new()).unwrap();
        fs::create_dir_all(&d.dir).unwrap();
        archive(&t.join("0.tgz"), &["a2", "b2"]);
        assert!(d.switch(&c, |_| t.join("0.tgz")).unwrap_err().contains("not in the downloads"));
        let b = fs::read(t.join("0.tgz")).unwrap();
        fs::write(t.join("0.tgz"), &b[..b.len() / 2]).unwrap();
        assert!(d.switch(&c, |_| t.join("0.tgz")).is_err());
        assert_eq!(archives(&c), BTreeSet::from([0]));
        // a wrong mode alone needs no download
        let old = Old::File { meta: M, size: 1, sha: sha("x") };
        let new = New::File { meta: Meta { mode: 0o755, ..M }, size: 1, sha: sha("x"), archive: 1 };
        assert!(archives(&[Change { path: "x".into(), old, new, config: false }]).is_empty());
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn release() {
        let h = "ab".repeat(32);
        let t = format!(
            "mpkg system 1\nid t\nname T OS\nversion 2\narch amd64\nfrom 1\npackages https://x/p\n\
             index i.gz 10 {h}\narchive a.tgz 20 {h}\narchive b.tgz 30 {h}\n"
        );
        let r = Release::parse(&t).unwrap();
        assert_eq!((r.name.as_str(), r.archives.len(), r.archives[1].size), ("T OS", 2, 30));
        for (a, b) in [("system 1", "system 2"), ("version 2", "version ../2"), ("a.tgz", "../a.tgz"), ("abab", "ABAB"), ("index", "indox")] {
            assert!(Release::parse(&t.replacen(a, b, 1)).is_err(), "{}", b);
        }
    }

    #[test]
    fn accounts() {
        let have = "root:x:0:0\nme:x:1000:100\nother:x:37:37";
        let want: Vec<String> = ["root:*:0:0", "_new:*:36:36", "_taken:*:37:37"].map(String::from).to_vec();
        let mut added = Vec::new();
        assert_eq!(
            add_accounts(have, &want, &mut added).unwrap(),
            "root:x:0:0\nme:x:1000:100\nother:x:37:37\n_new:*:36:36\n"
        );
        assert_eq!(added, ["_new"]);
        assert!(add_accounts(have, &want[..1], &mut added).is_none());
    }

    #[test]
    fn needed() {
        let (d, x, t) = setup("space");
        let c = compare(&d.root, &x, &mut Vec::new()).unwrap();
        let (here, other) = space(&d.root, &d.dir, &c);
        // all on one disk: each change takes at least a block there
        assert!(here >= 4096 * c.len() as u64 && other == BATCH, "{} {}", here, other);
        fs::remove_dir_all(t).unwrap();
    }
}
