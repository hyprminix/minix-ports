//! The work in progress, on disk: what an interrupted install or upgrade
//! (power cut, closed terminal) still has to do, and what it takes to do
//! the package it was at once more.
//!
//! pkg_add -U registers the new version, deletes the old one and then
//! extracts the new one; stopped in between, neither is complete.  So:
//!
//!   journal    the packages still to do, in order; the first one may be
//!              "started".  Replaced as a whole by rename(2).
//!   old/NAME   the database entry of the version it replaces, copied
//!              before the package is started
//!   mpkg       a copy of this program, as mpkg itself may be replaced
//!
//! After a power cut there is more to it: the file system has no journal, so
//! a name can lead to an inode that was deleted and used again for something
//! else, which fsck cannot know.  A file can be in a directory's place, and
//! two files can be one.  So whatever of the package was touched since it was
//! started goes before it is installed again.
//!
//! and /etc/rc.d/mpkg, which finishes the work at the next boot.

use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

const HEADER: &str = "mpkg journal 1";
const HOOK: &str = include_str!("../rc/mpkg");

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub pkgname: String,
    pub file_name: String,
    pub sha256: String,
    pub automatic: bool,
    /// the installed package it replaces
    pub old: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Journal {
    /// the first item was started
    pub started: bool,
    pub items: Vec<Item>,
}

pub struct Dir {
    pub state: PathBuf,
    /// where the boot script goes (/etc/rc.d/mpkg)
    pub hook: PathBuf,
}

fn err(p: &Path) -> impl Fn(io::Error) -> String + '_ {
    move |e| format!("{}: {}", p.display(), e)
}

pub fn sync() {
    extern "C" {
        #[link_name = "sync"]
        fn c_sync();
    }
    // SAFETY: no arguments, cannot fail.
    unsafe { c_sync() }
}

/// A name from the journal that is used as a file name.
fn plain(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('.') && !s.contains('/')
}

impl Journal {
    pub fn text(&self) -> String {
        let mut t = format!("{}\n{}\n", HEADER, if self.started { "started" } else { "waiting" });
        for i in &self.items {
            t += &format!(
                "{} {} {} {} {}\n",
                i.pkgname,
                i.file_name,
                i.sha256,
                if i.automatic { "automatic" } else { "manual" },
                i.old.as_deref().unwrap_or("-")
            );
        }
        t + "end\n"
    }

    pub fn parse(t: &str) -> Option<Journal> {
        let mut l = t.lines();
        if l.next()? != HEADER {
            return None;
        }
        let started = match l.next()? {
            "started" => true,
            "waiting" => false,
            _ => return None,
        };
        let mut items = Vec::new();
        loop {
            let line = l.next()?;
            if line == "end" {
                return Some(Journal { started, items });
            }
            let f: Vec<&str> = line.split(' ').collect();
            let [pkgname, file_name, sha256, auto, old] = f[..] else { return None };
            if !plain(pkgname) || !plain(file_name) || (old != "-" && !plain(old)) {
                return None;
            }
            items.push(Item {
                pkgname: pkgname.into(),
                file_name: file_name.into(),
                sha256: sha256.into(),
                automatic: auto == "automatic",
                old: (old != "-").then(|| old.to_string()),
            });
        }
    }
}

/// Remove a directory, or what is in its place.
fn remove_dir(p: &Path) -> Result<(), String> {
    let r = match fs::symlink_metadata(p) {
        Ok(m) if !m.is_dir() => fs::remove_file(p),
        _ => fs::remove_dir_all(p),
    };
    match r {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(err(p)(e)),
        _ => Ok(()),
    }
}

/// A database entry: a directory of plain files.
pub fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    remove_dir(to)?;
    fs::create_dir_all(to).map_err(err(to))?;
    for e in fs::read_dir(from).map_err(err(from))? {
        let e = e.map_err(err(from))?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if e.file_type().map_err(err(&src))?.is_symlink() {
            symlink(fs::read_link(&src).map_err(err(&src))?, &dst).map_err(err(&dst))?;
        } else {
            fs::copy(&src, &dst).map_err(err(&src))?;
        }
    }
    Ok(())
}

impl Dir {
    fn file(&self) -> PathBuf {
        self.state.join("journal")
    }

    pub fn exists(&self) -> bool {
        self.file().exists()
    }

    pub fn read(&self) -> Result<Option<Journal>, String> {
        let f = self.file();
        match fs::read_to_string(&f) {
            Ok(t) => match Journal::parse(&t) {
                Some(j) => Ok(Some(j)),
                None => Err(format!("{} is damaged", f.display())),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(err(&f)(e)),
        }
    }

    pub fn write(&self, j: &Journal) -> Result<(), String> {
        let (f, tmp) = (self.file(), self.state.join("journal.new"));
        let mut o = File::create(&tmp).map_err(err(&tmp))?;
        o.write_all(j.text().as_bytes()).map_err(err(&tmp))?;
        o.sync_all().map_err(err(&tmp))?;
        fs::rename(&tmp, &f).map_err(err(&f))?;
        sync();
        Ok(())
    }

    /// Before the first package: the journal, the boot script and the copy
    /// of this program.
    pub fn begin(&self, j: &Journal) -> Result<(), String> {
        let me = std::env::current_exe().map_err(|e| format!("this program: {}", e))?;
        let (copy, tmp) = (self.state.join("mpkg"), self.state.join("mpkg.new"));
        // after an interruption this is that copy
        if fs::canonicalize(&me).ok() != fs::canonicalize(&copy).ok() {
            fs::copy(&me, &tmp).map_err(err(&tmp))?;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)).map_err(err(&tmp))?;
            fs::rename(&tmp, &copy).map_err(err(&copy))?;
        }
        if let Some(d) = self.hook.parent() {
            if d.is_dir() {
                fs::write(&self.hook, HOOK).map_err(err(&self.hook))?;
                fs::set_permissions(&self.hook, fs::Permissions::from_mode(0o555))
                    .map_err(err(&self.hook))?;
            }
        }
        sync();
        self.write(j)
    }

    /// The first package is about to be changed.
    pub fn start(&self, j: &mut Journal, dbdir: &Path) -> Result<(), String> {
        let saved = self.state.join("old");
        remove_dir(&saved)?;
        // its time is when the package was started
        fs::create_dir_all(&saved).map_err(err(&saved))?;
        if let Some(old) = &j.items[0].old {
            copy_dir(&dbdir.join(old), &saved.join(old))?;
            sync();
        }
        j.started = true;
        self.write(j)
    }

    /// Back to the database of before the first package was started.  Its
    /// files are as the interruption left them.
    pub fn restore(&self, j: &Journal, dbdir: &Path) -> Result<(), String> {
        let i = &j.items[0];
        remove_dir(&dbdir.join(&i.pkgname))?;
        remove_dir(&dbdir.join(format!("{}.xxxxxx", i.pkgname)))?;
        if let Some(old) = &i.old {
            copy_dir(&self.state.join("old").join(old), &dbdir.join(old))?;
        }
        Ok(())
    }

    /// Remove those of `files` (of the old and the new version) that were
    /// touched since the package was started, and files where `files` need
    /// a directory.  Not touched: what the user or another package put there.
    pub fn clear(&self, files: &[PathBuf], prefix: &Path) -> Result<(), String> {
        let saved = self.state.join("old");
        let since = fs::metadata(&saved).map_err(err(&saved))?.mtime();
        for f in files.iter().filter(|f| f.starts_with(prefix)) {
            let parents: Vec<&Path> =
                f.ancestors().skip(1).take_while(|d| *d != prefix && d.starts_with(prefix)).collect();
            for d in parents.into_iter().rev() {
                // (a link to a directory is fine)
                if fs::symlink_metadata(d).map(|m| m.is_file()).unwrap_or(false) {
                    fs::remove_file(d).map_err(err(d))?;
                }
            }
            if let Ok(m) = fs::symlink_metadata(f) {
                if !m.is_dir() && m.ctime() >= since {
                    fs::remove_file(f).map_err(err(f))?;
                }
            }
        }
        Ok(())
    }

    /// The first package is done.
    pub fn done(&self, j: &mut Journal) -> Result<(), String> {
        // its files have to be on disk before the journal forgets it
        sync();
        j.items.remove(0);
        j.started = false;
        if j.items.is_empty() {
            return self.end();
        }
        self.write(j)
    }

    /// Nothing is left to do, or it was given up.
    pub fn end(&self) -> Result<(), String> {
        let f = self.file();
        match fs::remove_file(&f) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(err(&f)(e)),
            _ => {}
        }
        sync();
        let _ = fs::remove_dir_all(self.state.join("old"));
        let _ = fs::remove_file(self.state.join("mpkg"));
        if fs::read_to_string(&self.hook).map(|t| t == HOOK).unwrap_or(false) {
            let _ = fs::remove_file(&self.hook);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: &str, old: Option<&str>) -> Item {
        Item {
            pkgname: n.into(),
            file_name: format!("{}.tgz", n),
            sha256: "00ff".into(),
            automatic: old.is_none(),
            old: old.map(String::from),
        }
    }

    fn setup(name: &str) -> (Dir, PathBuf) {
        let t = std::env::temp_dir().join(format!("mpkg-test-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&t);
        for d in ["state", "rc.d", "db/a-1"] {
            fs::create_dir_all(t.join(d)).unwrap();
        }
        fs::write(t.join("db/a-1/+CONTENTS"), "@name a-1\n").unwrap();
        fs::write(t.join("db/a-1/+REQUIRED_BY"), "b-1\n").unwrap();
        (Dir { state: t.join("state"), hook: t.join("rc.d/mpkg") }, t)
    }

    #[test]
    fn text() {
        let j = Journal { started: true, items: vec![item("a-2", Some("a-1")), item("b-1nb3", None)] };
        assert_eq!(Journal::parse(&j.text()), Some(j.clone()));
        // cut off anywhere: not taken for a shorter list
        let t = j.text();
        for n in 0..t.len() - 1 {
            assert_eq!(Journal::parse(&t[..n]), None, "{}", n);
        }
        // names that would leave the directory
        assert_eq!(Journal::parse(&t.replace("a-1", "../a-1")), None);
        assert_eq!(Journal::parse(&t.replace("a-2.tgz", "/a-2.tgz")), None);
        assert_eq!(Journal::parse(&t.replace("a-2 ", ".. ")), None);
    }

    #[test]
    fn mixed_up() {
        let (d, t) = setup("mixed");
        let (db, pre) = (t.join("db"), t.join("pkg"));
        for n in ["bin", "share/doc"] {
            fs::create_dir_all(pre.join(n)).unwrap();
        }
        fs::write(pre.join("bin/before"), "the user's").unwrap();
        // times are whole seconds in MINIX
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let mut j = Journal { started: false, items: vec![item("a-2", Some("a-1"))] };
        d.begin(&j).unwrap();
        d.start(&mut j, &db).unwrap();
        // the old entry and a directory are files, two names are one file
        fs::remove_dir_all(db.join("a-1")).unwrap();
        fs::write(pre.join("bin/new"), "x").unwrap();
        fs::hard_link(pre.join("bin/new"), db.join("a-1")).unwrap();
        fs::hard_link(pre.join("bin/new"), pre.join("bin/old")).unwrap();
        fs::hard_link(pre.join("bin/new"), pre.join("share/a")).unwrap();
        d.restore(&j, &db).unwrap();
        assert!(db.join("a-1/+CONTENTS").exists());
        let f: Vec<PathBuf> =
            ["bin/before", "bin/new", "bin/old", "share/a/b/c", "share/doc", "../x"].iter().map(|n| pre.join(n)).collect();
        d.clear(&f, &pre).unwrap();
        let left: Vec<bool> = ["bin/before", "bin/new", "bin/old", "share/a", "share/doc"]
            .iter()
            .map(|n| pre.join(n).exists())
            .collect();
        assert_eq!(left, [true, false, false, false, true]);
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn interrupted() {
        let (d, t) = setup("interrupted");
        let db = t.join("db");
        let mut j = Journal { started: false, items: vec![item("a-2", Some("a-1")), item("c-1", None)] };
        assert!(d.read().unwrap().is_none());
        d.begin(&j).unwrap();
        assert!(d.hook.exists() && d.state.join("mpkg").exists());
        d.start(&mut j, &db).unwrap();
        // pkg_add -U: the new entry, +REQUIRED_BY moved there, the old one gone
        fs::create_dir(db.join("a-2")).unwrap();
        fs::rename(db.join("a-1/+REQUIRED_BY"), db.join("a-2/+REQUIRED_BY")).unwrap();
        fs::remove_dir_all(db.join("a-1")).unwrap();
        let mut k = d.read().unwrap().unwrap();
        assert_eq!(k, j);
        for _ in 0..2 {
            // also when the repair is interrupted
            d.restore(&k, &db).unwrap();
            assert!(!db.join("a-2").exists());
            assert_eq!(fs::read_to_string(db.join("a-1/+REQUIRED_BY")).unwrap(), "b-1\n");
        }
        d.done(&mut k).unwrap();
        assert_eq!(d.read().unwrap().unwrap(), Journal { started: false, items: vec![item("c-1", None)] });
        d.start(&mut k, &db).unwrap();
        fs::create_dir(db.join("c-1")).unwrap();
        d.restore(&k, &db).unwrap();
        assert!(!db.join("c-1").exists() && db.join("a-1").exists());
        d.done(&mut k).unwrap();
        assert!(!d.exists() && !d.hook.exists());
        assert_eq!(fs::read_dir(&d.state).unwrap().count(), 0);
        fs::remove_dir_all(t).unwrap();
    }
}
