//! The commands "mpkg system ...": see system.rs for how it is done.

use super::*;
use crate::system::{self, Blob, Change, Dir, Index, New, Old, Phase, Release, State};

/// Where the newest release is described (system-ARCH).
const DEFAULT_SOURCE: &str = "https://github.com/hyprminix/hyprminix/releases/latest/download";
const SYSTEM: &str = "/usr/pkg/var/db/mpkg/system";
const DOWNLOADS: &str = "/usr/pkg/var/cache/mpkg/system";
/// To /etc/rc.d/mpkg_system: restart now.
const RESTART: u8 = 10;

pub fn run(ctx: &Ctx, args: &[String]) -> Res<ExitCode> {
    let a: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
    match a[..] {
        [] | ["status"] => status(),
        ["check"] => check(ctx),
        ["upgrade"] => upgrade(ctx),
        ["undo"] => undo(ctx),
        ["keep"] => keep(ctx),
        ["boot"] => return boot(ctx, false),
        ["boot", "undo"] => return boot(ctx, true),
        _ => Err("system: check, upgrade, undo or keep".into()),
    }?;
    Ok(ExitCode::SUCCESS)
}

fn dir() -> Dir {
    Dir { root: PathBuf::from("/"), dir: PathBuf::from(SYSTEM) }
}

/// Other changes have to wait for a system upgrade to be complete.
pub fn guard() -> Res<()> {
    match dir().state()?.map(|s| s.phase) {
        Some(Phase::Switching) => Err("an upgrade of the system was interrupted: \
                                       \"mpkg system upgrade\" finishes it".into()),
        Some(Phase::Undoing) => Err("going back to the old system was interrupted: \
                                     \"mpkg system undo\" finishes it".into()),
        Some(Phase::Switched) => Err("the system was upgraded: restart the computer first".into()),
        Some(Phase::Done) | None => Ok(()),
    }
}

/// A field of /etc/os-release.
fn os_field(key: &str, default: &str) -> String {
    let t = fs::read_to_string("/etc/os-release").unwrap_or_default();
    t.lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.trim_matches('"').to_string())
        .unwrap_or_else(|| default.into())
}

/// The description of the newest release, if its signature is right.
fn newest(ctx: &Ctx, to: &Path) -> Res<(Release, String)> {
    let source = setting("MPKG_SYSTEM", "system").unwrap_or_else(|| DEFAULT_SOURCE.into());
    mkdirs(&to.to_string_lossy())?;
    let name = format!("system-{}", ARCH);
    let (f, sig) = (to.join("system"), to.join("system.sig"));
    fetch::fetch(&source, &name, &f, true)?;
    fetch::fetch(&source, &format!("{}.sig", name), &sig, true)?;
    let read = |p: &Path| fs::read_to_string(p).map_err(|e| format!("{}: {}", p.display(), e));
    let t = read(&f)?;
    repo::verify(t.as_bytes(), &read(&sig)?, &ctx.keys)?;
    let r = Release::parse(&t)?;
    let id = os_field("ID", "minix");
    if r.id != id || r.arch != ARCH {
        return Err(format!("{} is for {} ({}), and this is {} ({})", source, r.id, r.arch, id, ARCH));
    }
    // A newer release may come out on the way: stay with this one.
    let source = source.replace("/releases/latest/download", &format!("/releases/download/v{}", r.version));
    Ok((r, source))
}

fn newer(r: &Release) -> bool {
    Version::parse(&r.version) > Version::parse(&os_release())
}

fn check(ctx: &Ctx) -> Res<()> {
    let to = if is_root() { PathBuf::from(DOWNLOADS) } else { user_dir()? };
    let (r, _) = newest(ctx, &to)?;
    if newer(&r) {
        println!("{} {} -> {}", r.name, os_release(), r.version);
    } else if !ctx.quiet {
        println!("{} {} is the newest.", r.name, os_release());
    }
    Ok(())
}

fn status() -> Res<()> {
    println!("{} {}", os_field("NAME", "MINIX"), os_release());
    let Some(s) = dir().state()? else { return Ok(()) };
    println!(
        "{}",
        match s.phase {
            Phase::Switching => format!("The upgrade to {} was interrupted: \"mpkg system upgrade\" finishes it.", s.to),
            Phase::Undoing => format!("Going back to {} was interrupted: \"mpkg system undo\" finishes it.", s.from),
            Phase::Switched => format!("Upgraded to {}: restart the computer.", s.to),
            Phase::Done => format!(
                "Upgraded from {}.  \"mpkg system undo\" goes back to it, \"mpkg system keep\" \
                 deletes it ({}).",
                s.from,
                human(size_below(Path::new(SYSTEM)))
            ),
        }
    );
    Ok(())
}

fn size_below(d: &Path) -> u64 {
    fs::read_dir(d).map_or(0, |rd| {
        rd.flatten()
            .map(|e| match e.metadata() {
                Ok(m) if m.is_dir() => size_below(&e.path()),
                Ok(m) => m.len(),
                Err(_) => 0,
            })
            .sum()
    })
}

fn good(f: &Path, size: u64, sha: &str) -> bool {
    fs::metadata(f).map(|m| m.len() == size).unwrap_or(false) && system::sha_of(f).map(|s| s == sha).unwrap_or(false)
}

/// Fetch a file of the release, unless it is there from an earlier try.
fn get(ctx: &Ctx, source: &str, b: &Blob) -> Res<PathBuf> {
    let f = Path::new(DOWNLOADS).join(&b.name);
    if !good(&f, b.size, &b.sha256) {
        if !ctx.quiet {
            println!("Fetching {} ({})", b.name, human(b.size));
        }
        fetch::fetch(source, &b.name, &f, ctx.quiet)?;
        if !good(&f, b.size, &b.sha256) {
            let _ = fs::remove_file(&f);
            return Err(format!("{}: checksum mismatch: download damaged or not the signed file", b.name));
        }
    }
    Ok(f)
}

fn bootcfg() -> Res<()> {
    let o = Command::new("/bin/update_bootcfg").output().map_err(|e| format!("update_bootcfg: {}", e))?;
    if !o.status.success() {
        return Err(format!("update_bootcfg: {}", String::from_utf8_lossy(&o.stderr).trim()));
    }
    system::sync_all();
    Ok(())
}

fn upgrade(ctx: &Ctx) -> Res<()> {
    lock()?;
    let d = dir();
    match d.state()? {
        Some(s) if s.phase == Phase::Switching => {
            println!("The upgrade to {} was interrupted: finishing it.", s.to);
            switch(ctx, &d, s)?;
            restart_notice();
            return Ok(());
        }
        Some(s) if s.phase == Phase::Done => {}
        _ => guard()?,
    }
    if resume(ctx)? && !ctx.quiet {
        println!("The interrupted work is done.");
    }
    let (r, source) = newest(ctx, Path::new(DOWNLOADS))?;
    if !newer(&r) {
        println!("{} {} is the newest.", r.name, os_release());
        return Ok(());
    }
    let from = os_release();
    if Version::parse(&from) < Version::parse(&r.from) {
        return Err(format!("{} can be upgraded to only from {} on; this is {}", r.version, r.from, from));
    }
    println!("{} {} -> {}", r.name, from, r.version);
    if !ctx.quiet {
        println!("Comparing it with this system ...");
    }
    let f = get(ctx, &source, &r.index)?;
    let index = repo::gunzip(&fs::read(&f).map_err(|e| e.to_string())?)?;
    let index = Index::parse(&index, |set| Path::new("/etc/mtree").join(format!("set.{}", set)).exists())?;
    let mut notes = Vec::new();
    let changes = system::compare(&d.root, &index, &mut notes)?;
    let archives: Vec<&Blob> = system::archives(&changes)
        .into_iter()
        .map(|a| r.archives.get(a).ok_or("the list of files names an archive that is not there"))
        .collect::<Result<_, _>>()?;

    // The packages for it.
    let pctx = Ctx { repo: setting("MPKG_REPO", "repo").unwrap_or(r.packages.clone()), quiet: true, ..ctx.clone() };
    let list = Path::new(DOWNLOADS).join("list");
    fetch_list(&pctx, &list)?;
    let s = read_list(&pctx, &list)?;
    let inst = db::read(&ctx.dbdir);
    let plan = upgrade_plan(&s, &inst, &inst.keys().cloned().collect::<Vec<_>>(), true)?;

    let count = |f: fn(&Change) -> bool| changes.iter().filter(|c| f(c)).count();
    println!(
        "  {} files to replace, {} new, {} to remove",
        count(|c| matches!(c.old, Old::File { .. } | Old::Link(_)) && c.new != New::Gone),
        count(|c| matches!(c.old, Old::Absent) && !matches!(c.new, New::Dir(_))),
        count(|c| c.new == New::Gone)
    );
    if !plan.is_empty() {
        println!("  {} package{} to upgrade", plan.len(), if plan.len() == 1 { "" } else { "s" });
    }
    let cached = |p: &Step| good(&Path::new(CACHE).join(&p.entry.file_name), p.entry.file_size, &p.entry.sha256);
    let dl: u64 = archives
        .iter()
        .filter(|b| !good(&Path::new(DOWNLOADS).join(&b.name), b.size, &b.sha256))
        .map(|b| b.size)
        .chain(plan.iter().filter(|p| !cached(p)).map(|p| p.entry.file_size))
        .sum();
    println!("  {} to download", human(dl));
    for n in &notes {
        println!("  {}", n);
    }
    // The old files and packages stay, to go back to.
    let (mut here, mut other) = system::space(&d.root, &d.dir, &changes);
    let kernel = size_below(Path::new("/boot/minix_default"));
    here += dl + plan.iter().map(|p| p.entry.size_pkg).sum::<u64>();
    if system::same_disk(&d.root, &d.dir) {
        here += other + kernel;
        other = 0;
    } else {
        other += kernel;
    }
    // what "forget" will free is not counted: it is known only afterwards
    for (at, need) in [(STATE, here), ("/", other)] {
        mkdirs(STATE)?;
        if let Some(free) = space_free(at).filter(|f| *f < need) {
            let hint = if d.state()?.is_some() { "; \"mpkg system keep\" frees what the last upgrade left" } else { "" };
            return Err(format!(
                "not enough disk space in {}: {} needed, {} free (nothing was changed){}",
                if at == "/" { "/" } else { "/usr" },
                human(need),
                human(free),
                hint
            ));
        }
    }
    if !confirm(ctx, "Upgrade the system?") {
        return Err("cancelled".into());
    }
    for b in &archives {
        get(ctx, &source, b)?;
    }
    let names: BTreeSet<&str> = plan.iter().map(|p| p.entry.file_name.as_str()).collect();
    clean_cache(|n| !names.contains(n));
    download(&Ctx { quiet: ctx.quiet, ..pctx.clone() }, &plan)?;

    // From here on things change.
    if d.state()?.is_some() {
        d.forget()?;
    }
    let _ = fs::remove_dir_all(&d.dir);
    mkdirs(SYSTEM)?;
    let text = fs::read_to_string(Path::new(DOWNLOADS).join("system")).map_err(|e| e.to_string())?;
    d.put("release", &text)?;
    d.put("changes", &system::write_changes(&changes))?;
    d.put("packages", &Journal { started: false, items: items(&plan) }.text())?;
    let mut acc = String::new();
    for (k, l) in [("user", &index.users), ("group", &index.groups)] {
        l.iter().for_each(|l| acc += &format!("{} {}\n", k, l));
    }
    d.put("accounts", &acc)?;
    let s = State { phase: Phase::Switching, name: r.name.clone(), from, to: r.version.clone() };
    d.keep_kernel(&s)?;
    d.hook()?;
    d.set_state(&s)?;
    switch(ctx, &d, s)?;
    restart_notice();
    Ok(())
}

fn restart_notice() {
    println!("The new system is in place.  Restart the computer to use it (shutdown -r now).");
}

/// Make the changes of an upgrade that is under way, from the start or from
/// where it was interrupted.
fn switch(ctx: &Ctx, d: &Dir, mut s: State) -> Res<()> {
    let c = d.changes()?;
    let p = d.dir.join("release");
    let r = Release::parse(&fs::read_to_string(&p).map_err(|e| format!("{}: {}", p.display(), e))?)?;
    if !ctx.quiet {
        println!("Installing {} {}: please leave the computer on.", s.name, s.to);
    }
    let none = Blob::default();
    d.switch(&c, |a| Path::new(DOWNLOADS).join(&r.archives.get(a).unwrap_or(&none).name))?;
    accounts(d)?;
    d.new_kernel(&s)?;
    bootcfg()?;
    s.phase = Phase::Switched;
    d.set_state(&s)?;
    for b in r.archives.iter().chain([&r.index]) {
        let _ = fs::remove_file(Path::new(DOWNLOADS).join(&b.name));
    }
    Ok(())
}

/// Users and groups that are new in this release.
fn accounts(d: &Dir) -> Res<()> {
    let t = fs::read_to_string(d.dir.join("accounts")).unwrap_or_default();
    for (kind, file) in [("group ", "etc/group"), ("user ", "etc/master.passwd")] {
        let want: Vec<String> = t.lines().filter_map(|l| l.strip_prefix(kind)).map(String::from).collect();
        let f = d.root.join(file);
        let have = fs::read_to_string(&f).map_err(|e| format!("{}: {}", f.display(), e))?;
        let mut added = Vec::new();
        let Some(new) = system::add_accounts(&have, &want, &mut added) else { continue };
        let tmp = f.with_extension("mpkg");
        system::write_like(&f, &tmp, &new)?;
        if kind == "user " {
            let o = Command::new("/usr/sbin/pwd_mkdb").arg("-p").arg(&tmp).output().map_err(|e| format!("pwd_mkdb: {}", e))?;
            if !o.status.success() {
                let _ = fs::remove_file(&tmp);
                return Err(format!("pwd_mkdb: {}", String::from_utf8_lossy(&o.stderr).trim()));
            }
        } else {
            fs::rename(&tmp, &f).map_err(|e| format!("{}: {}", f.display(), e))?;
        }
        println!("New {}s: {}", kind.trim(), added.join(" "));
    }
    Ok(())
}

fn undo(ctx: &Ctx) -> Res<()> {
    lock()?;
    let d = dir();
    let Some(s) = d.state()? else {
        return Err("there is no older system to go back to".into());
    };
    if s.phase != Phase::Undoing {
        println!("Going back from {} {} to {}.", s.name, s.to, s.from);
        if !confirm(ctx, "Proceed?") {
            return Err("cancelled".into());
        }
    }
    go_back(ctx, &d, s)?;
    println!("The old system is in place.  Restart the computer to use it (shutdown -r now).");
    Ok(())
}

fn go_back(ctx: &Ctx, d: &Dir, mut s: State) -> Res<()> {
    let c = d.changes()?;
    if s.phase != Phase::Undoing {
        d.can_undo(&c)?;
        s.phase = Phase::Undoing;
        d.set_state(&s)?;
    }
    if !ctx.quiet {
        println!("Putting {} {} back: please leave the computer on.", s.name, s.from);
    }
    let mut notes = Vec::new();
    packages_back(ctx, d)?;
    d.undo(&c, &mut notes)?;
    d.old_kernel(&s)?;
    bootcfg()?;
    for n in &notes {
        println!("  {}", n);
    }
    let _ = fs::remove_dir_all(DOWNLOADS);
    d.end()
}

fn keep(ctx: &Ctx) -> Res<()> {
    lock()?;
    guard()?;
    let d = dir();
    let Some(s) = d.state()? else {
        println!("Nothing to delete.");
        return Ok(());
    };
    println!("Deleting {} {}, which \"mpkg system undo\" would go back to.", s.name, s.from);
    if !confirm(ctx, "Proceed?") {
        return Err("cancelled".into());
    }
    d.forget()?;
    bootcfg()
}

/// At the start of the computer, before anyone can log in.
fn boot(ctx: &Ctx, back: bool) -> Res<ExitCode> {
    lock()?;
    let d = dir();
    let Some(mut s) = d.state()? else {
        return Ok(ExitCode::SUCCESS);
    };
    if back || s.phase == Phase::Undoing {
        go_back(ctx, &d, s)?;
        println!("Restarting ...");
        return Ok(ExitCode::from(RESTART));
    }
    let new = os_release() == s.to;
    if s.phase == Phase::Switching {
        println!("The upgrade to {} {} was interrupted: finishing it.", s.name, s.to);
        switch(ctx, &d, s.clone())?;
        s.phase = Phase::Switched;
        if !new {
            println!("Restarting ...");
            return Ok(ExitCode::from(RESTART));
        }
    }
    if s.phase == Phase::Switched && new {
        if let Err(e) = packages(ctx, &d) {
            eprintln!("mpkg: {}", e);
            eprintln!("mpkg: not all packages were upgraded: see to the cause, then run \"mpkg upgrade\"");
        }
        s.phase = Phase::Done;
        d.set_state(&s)?;
        println!("{} {} is ready.  (\"Go back to\" in the boot menu starts {} again.)", s.name, s.to, s.from);
    }
    Ok(ExitCode::SUCCESS)
}

// ---- packages --------------------------------------------------------

/// The packages for the new system, downloaded before the restart.
fn packages(ctx: &Ctx, d: &Dir) -> Res<()> {
    // the list they are from, for the next "mpkg"
    for n in ["pkg_summary.gz", "pkg_summary.gz.sig", "repo"] {
        let f = Path::new(DOWNLOADS).join("list").join(n);
        if f.exists() {
            fs::copy(&f, Path::new(STATE).join(n)).map_err(|e| format!("{}: {}", f.display(), e))?;
        }
    }
    let _ = fs::remove_dir_all(DOWNLOADS);
    let mut j = planned(d)?;
    if j.items.is_empty() {
        return Ok(());
    }
    println!("Upgrading {} package{} ...", j.items.len(), if j.items.len() == 1 { "" } else { "s" });
    save_packages(ctx, d, &j)?;
    if resume(ctx)? {
        return Ok(());
    }
    // those that an interrupted start had done already
    j.items.retain(|i| !ctx.dbdir.join(&i.pkgname).is_dir());
    if j.items.is_empty() {
        return Ok(());
    }
    journal_dir().begin(&j)?;
    run_journal(ctx, &mut j)
}

fn planned(d: &Dir) -> Res<Journal> {
    let f = d.dir.join("packages");
    let t = fs::read_to_string(&f).map_err(|e| format!("{}: {}", f.display(), e))?;
    Journal::parse(&t).ok_or_else(|| format!("{} is damaged", f.display()))
}

/// Keep the packages that are going to be replaced: another name for each
/// file, which costs nothing now, and their entries in the database.
fn save_packages(ctx: &Ctx, d: &Dir, j: &Journal) -> Res<()> {
    let to = d.dir.join("packages.old");
    if d.dir.join("packages.saved").exists() {
        return Ok(());
    }
    let _ = fs::remove_dir_all(&to);
    for old in j.items.iter().filter_map(|i| i.old.as_ref()) {
        let (files, entry) = (to.join(old).join("files"), to.join(old).join("entry"));
        fs::create_dir_all(&files).map_err(|e| format!("{}: {}", files.display(), e))?;
        journal::copy_dir(&ctx.dbdir.join(old), &entry)?;
        let list = fs::read(entry.join("+CONTENTS")).map_err(|e| format!("{}: {}", old, e))?;
        for (n, f) in plist_files(&list).iter().enumerate() {
            system::keep_as(f, &files.join(n.to_string()))?;
        }
    }
    system::sync_all();
    d.put("packages.saved", "")
}

/// Put them back.  Can be called again after it was interrupted.
fn packages_back(ctx: &Ctx, d: &Dir) -> Res<()> {
    if !d.dir.join("packages.saved").exists() {
        return Ok(());
    }
    let j = planned(d)?;
    if j.items.is_empty() {
        return Ok(());
    }
    println!("Putting {} package{} back ...", j.items.len(), if j.items.len() == 1 { "" } else { "s" });
    // what was not done yet need not be done any more
    journal_dir().end()?;
    let (mut old, mut new) = (BTreeSet::new(), BTreeSet::new());
    for i in &j.items {
        if let Ok(l) = fs::read(ctx.dbdir.join(&i.pkgname).join("+CONTENTS")) {
            new.extend(plist_files(&l));
        }
        let Some(o) = &i.old else { continue };
        let from = d.dir.join("packages.old").join(o);
        let list = fs::read(from.join("entry/+CONTENTS")).map_err(|e| format!("{}: {}", o, e))?;
        for (n, f) in plist_files(&list).into_iter().enumerate() {
            system::put_back(&from.join("files").join(n.to_string()), &f)?;
            old.insert(f);
        }
    }
    system::sync_all();
    for f in new.difference(&old).filter(|f| f.starts_with(PREFIX)) {
        let _ = fs::remove_file(f);
    }
    for i in &j.items {
        let _ = fs::remove_dir_all(ctx.dbdir.join(&i.pkgname));
        let _ = fs::remove_dir_all(ctx.dbdir.join(format!("{}.xxxxxx", i.pkgname)));
        if let Some(o) = &i.old {
            journal::copy_dir(&d.dir.join("packages.old").join(o).join("entry"), &ctx.dbdir.join(o))?;
        }
    }
    pkg_admin(&["rebuild"])?;
    pkg_admin(&["rebuild-tree"])?;
    // the list for the old system is fetched again
    for n in ["pkg_summary.gz", "pkg_summary.gz.sig", "repo"] {
        let _ = fs::remove_file(Path::new(STATE).join(n));
    }
    system::sync_all();
    Ok(())
}
