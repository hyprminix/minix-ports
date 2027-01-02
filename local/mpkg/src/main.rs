//! mpkg - package manager for MINIX (minix-ports Phase 17).
//!
//! Installs binary packages (pkgsrc format) from a signed repository: the
//! repository's pkg_summary.gz, checked against its ed25519 signature,
//! lists the packages, their dependencies and SHA-256 checksums.  mpkg
//! works out what to install, downloads and checks it, and leaves the
//! installing and removing to the base system's pkg_add and pkg_delete, so
//! pkg_install's database (/usr/pkg/var/db/pkg) and tools stay the truth.

mod db;
mod fetch;
mod journal;
mod repo;
mod syscmd;
mod system;
mod version;

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, File};
use std::io::{self, BufRead, Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use journal::{Item, Journal};
use repo::{Entry, Summary};
use version::{Pattern, Version};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The packages for the running release: <this>-<uname -r>-<arch>.
const DEFAULT_REPO_BASE: &str =
    "https://github.com/hyprminix/minix-ports/releases/download/packages-minix";
#[cfg(target_arch = "x86_64")]
const ARCH: &str = "amd64";
#[cfg(target_arch = "x86")]
const ARCH: &str = "i386";
const CONF: &str = "/usr/pkg/etc/mpkg.conf";
const KEYDIR: &str = "/usr/pkg/etc/mpkg/keys";
const STATE: &str = "/usr/pkg/var/db/mpkg";
const CACHE: &str = "/usr/pkg/var/cache/mpkg";
const RC_HOOK: &str = "/etc/rc.d/mpkg";
const PREFIX: &str = "/usr/pkg";
const PKG_DBDIR: &str = "/usr/pkg/var/db/pkg";
/// The minix-ports signing key (pkg/signrepo.sh).
const BUILTIN_KEYS: &str = include_str!("../keys/minix-ports.pub");

const USAGE: &str = "usage: mpkg [-y] [-q] command [args]

commands:
  update             fetch the package list from the repository
  check              look for upgrades and list them; installs nothing and
                     needs no root
  search WORD...     list packages whose name or description has every WORD
  info PKG...        show a package (repository and installed versions)
  list               list installed packages (* = installed as a dependency)
  table              all packages for other programs, one a line with tabs
                     between: name, state, version, installed version, size
                     of the download, packages that need it, summary.  State:
                     - not installed, i installed, a as a dependency; u or U
                     instead of i or a: there is an upgrade
  install PKG...     install packages and what they need
  upgrade [PKG...]   upgrade installed packages (all without arguments)
  remove PKG...      remove packages (-r: and the packages that need them)
  autoremove         remove dependencies nothing needs any more
  repair             finish an install or upgrade that was interrupted
                     (--drop: give it up instead)
  system check       is there a new release of the system itself?
  system upgrade     upgrade the system (kernel, services, programs) and then
                     the packages; takes effect at the next start
  system undo        go back to the system before the last upgrade, with its
                     packages; also in the boot menu (\"Go back to ...\")
  system keep        delete that older system, to free disk space
  clean              delete downloads left by an install that failed
  version            print mpkg's version

options:
  -y   do not ask for confirmation
  -q   less output
  -r   (remove) also remove the packages that depend on them

The repository is MPKG_REPO, else the \"repo =\" line of /usr/pkg/etc/mpkg.conf,
else the minix-ports packages on GitHub for this release (uname -r).
Releases of the system: MPKG_SYSTEM, else the \"system =\" line, else GitHub.";

#[derive(Clone)]
struct Ctx {
    yes: bool,
    quiet: bool,
    recursive: bool,
    repo: String,
    keys: Vec<String>,
    dbdir: PathBuf,
}

type Res<T> = Result<T, String>;

fn main() -> ExitCode {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let mut ctx = Ctx {
        yes: false,
        quiet: false,
        recursive: false,
        repo: String::new(),
        keys: Vec::new(),
        dbdir: PathBuf::from(env::var("PKG_DBDIR").unwrap_or_else(|_| PKG_DBDIR.into())),
    };
    args.retain(|a| match a.as_str() {
        "-y" | "--yes" => { ctx.yes = true; false }
        "-q" | "--quiet" => { ctx.quiet = true; false }
        "-r" | "--recursive" => { ctx.recursive = true; false }
        _ => true,
    });
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        println!("{}", USAGE);
        return if args.is_empty() { ExitCode::FAILURE } else { ExitCode::SUCCESS };
    }
    ctx.repo = repo_url();
    ctx.keys = trusted_keys();
    let cmd = args.remove(0);
    if matches!(cmd.as_str(), "update" | "check" | "search" | "info" | "list") {
        unfinished_notice();
    }
    if matches!(cmd.as_str(), "check" | "search" | "info" | "list" | "table") {
        end_on_sigpipe();
    }
    let r = match cmd.as_str() {
        "update" => cmd_update(&ctx),
        "check" => cmd_check(&ctx),
        "table" => cmd_table(&ctx),
        "search" => cmd_search(&ctx, &args),
        "info" => cmd_info(&ctx, &args),
        "list" => cmd_list(&ctx),
        "install" => cmd_install(&ctx, &args),
        "upgrade" => cmd_upgrade(&ctx, &args),
        "remove" | "delete" => cmd_remove(&ctx, &args),
        "autoremove" => cmd_autoremove(&ctx),
        "repair" => cmd_repair(&ctx, &args),
        "system" => match syscmd::run(&ctx, &args) {
            Ok(c) => return c,
            Err(e) => Err(e),
        },
        "clean" => cmd_clean(),
        "version" | "--version" => { println!("mpkg {}", VERSION); Ok(()) }
        _ => Err(format!("unknown command {:?} (mpkg help)", cmd)),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mpkg: {}", e);
            ExitCode::FAILURE
        }
    }
}

/// A setting: from the environment, else from mpkg.conf.
fn setting(var: &str, key: &str) -> Option<String> {
    if let Some(v) = env::var(var).ok().filter(|v| !v.is_empty()) {
        return Some(v);
    }
    let t = fs::read_to_string(CONF).ok()?;
    t.lines()
        .filter_map(|l| l.split('#').next().unwrap_or("").split_once('='))
        .find(|(k, v)| k.trim() == key && !v.trim().is_empty())
        .map(|(_, v)| v.trim().to_string())
}

fn repo_url() -> String {
    setting("MPKG_REPO", "repo").unwrap_or_else(|| format!("{}-{}-{}", DEFAULT_REPO_BASE, os_release(), ARCH))
}

#[repr(C)]
struct Utsname {
    sysname: [u8; 256],
    nodename: [u8; 256],
    release: [u8; 256],
    version: [u8; 256],
    machine: [u8; 256],
}

extern "C" {
    fn uname(u: *mut Utsname) -> i32;
    fn geteuid() -> u32;
    fn signal(sig: i32, action: usize) -> usize;
}

/// End quietly, as other programs do, when nobody reads the output any
/// more (mpkg list | head); Rust ignores SIGPIPE and println! panics.  Not for
/// commands that change something: those go on.
fn end_on_sigpipe() {
    const SIGPIPE: i32 = 13;
    const SIG_DFL: usize = 0;
    // SAFETY: no handler is set, only the default action.
    unsafe { signal(SIGPIPE, SIG_DFL) };
}

fn is_root() -> bool {
    // SAFETY: geteuid() takes nothing and cannot fail.
    unsafe { geteuid() == 0 }
}

/// uname -r: "4.0.0"
fn os_release() -> String {
    let mut u = Utsname {
        sysname: [0; 256],
        nodename: [0; 256],
        release: [0; 256],
        version: [0; 256],
        machine: [0; 256],
    };
    // SAFETY: uname() fills the struct (sys/utsname.h, _SYS_NMLN 256).
    if unsafe { uname(&mut u) } != 0 {
        return "unknown".into();
    }
    let n = u.release.iter().position(|&c| c == 0).unwrap_or(256);
    String::from_utf8_lossy(&u.release[..n]).into_owned()
}

fn trusted_keys() -> Vec<String> {
    let mut keys: Vec<String> = BUILTIN_KEYS
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect();
    if let Ok(rd) = fs::read_dir(KEYDIR) {
        for e in rd.flatten() {
            if e.path().extension().map(|x| x == "pub").unwrap_or(false) {
                if let Ok(t) = fs::read_to_string(e.path()) {
                    keys.extend(
                        t.lines()
                            .map(|l| l.trim())
                            .filter(|l| !l.is_empty() && !l.starts_with('#'))
                            .map(String::from),
                    );
                }
            }
        }
    }
    keys
}

fn mkdirs(p: &str) -> Res<()> {
    fs::create_dir_all(p).map_err(|e| format!("{}: {}", p, e))
}

// ---- the package list ------------------------------------------------

fn cmd_update(ctx: &Ctx) -> Res<()> {
    fetch_list(ctx, Path::new(STATE))
}

/// Fetch the package list into a directory, if its signature is right.
fn fetch_list(ctx: &Ctx, dir: &Path) -> Res<()> {
    mkdirs(&dir.to_string_lossy())?;
    let gz = dir.join("pkg_summary.gz.new");
    let sig = dir.join("pkg_summary.gz.sig.new");
    if !ctx.quiet {
        println!("Fetching the package list from {}", ctx.repo);
    }
    fetch::fetch(&ctx.repo, "pkg_summary.gz", &gz, true)?;
    fetch::fetch(&ctx.repo, "pkg_summary.gz.sig", &sig, true)
        .map_err(|e| format!("{} (the repository is not signed?)", e))?;
    let data = fs::read(&gz).map_err(|e| e.to_string())?;
    let sigtext = fs::read_to_string(&sig).map_err(|e| e.to_string())?;
    let key = repo::verify(&data, &sigtext, &ctx.keys)?;
    let summary = repo::parse_summary(&repo::gunzip(&data)?)?;
    fs::rename(&gz, dir.join("pkg_summary.gz")).map_err(|e| e.to_string())?;
    fs::rename(&sig, dir.join("pkg_summary.gz.sig")).map_err(|e| e.to_string())?;
    fs::write(dir.join("repo"), format!("{}\n", ctx.repo)).map_err(|e| e.to_string())?;
    if !ctx.quiet {
        println!(
            "{} packages, signed by key {}…",
            summary.len(),
            &key[..16.min(key.len())]
        );
    }
    Ok(())
}

/// Where a user other than root keeps a copy of the package list.
fn user_dir() -> Res<PathBuf> {
    let set = |v: &str| env::var_os(v).filter(|d| !d.is_empty()).map(PathBuf::from);
    set("XDG_CACHE_HOME")
        .or_else(|| set("HOME").map(|h| h.join(".cache")))
        .map(|d| d.join("mpkg"))
        .ok_or_else(|| "HOME is not set".into())
}

/// When the list in this directory was fetched, if it is from our repository.
fn list_time(ctx: &Ctx, dir: &Path) -> Option<std::time::SystemTime> {
    let repo = fs::read_to_string(dir.join("repo")).ok()?;
    if repo.trim() != ctx.repo {
        return None;
    }
    fs::metadata(dir.join("pkg_summary.gz")).ok()?.modified().ok()
}

/// The verified package list (fetched first when there is none, or when
/// it came from another repository).  Users other than root cannot write the
/// system's copy and may have a newer one of their own.
fn summary(ctx: &Ctx) -> Res<Summary> {
    let mut dir = PathBuf::from(STATE);
    if is_root() {
        if list_time(ctx, &dir).is_none() {
            cmd_update(ctx)?;
        }
    } else {
        let own = user_dir()?;
        if list_time(ctx, &own).max(list_time(ctx, &dir)).is_none() {
            fetch_list(&Ctx { quiet: true, ..ctx.clone() }, &own)?;
        }
        if list_time(ctx, &own) > list_time(ctx, &dir) {
            dir = own;
        }
    }
    read_list(ctx, &dir)
}

fn read_list(ctx: &Ctx, dir: &Path) -> Res<Summary> {
    let gz = dir.join("pkg_summary.gz");
    let data = fs::read(&gz).map_err(|e| format!("{}: {}", gz.display(), e))?;
    let sig = fs::read_to_string(dir.join("pkg_summary.gz.sig"))
        .map_err(|e| format!("signature: {}", e))?;
    repo::verify(&data, &sig, &ctx.keys)?;
    repo::parse_summary(&repo::gunzip(&data)?)
}

/// Is the repository's version newer than the installed one?
fn has_upgrade(e: &Entry, i: &db::Installed) -> bool {
    Version::parse(&e.version) > Version::parse(&i.version)
}

fn cmd_check(ctx: &Ctx) -> Res<()> {
    let dir = if is_root() { PathBuf::from(STATE) } else { user_dir()? };
    fetch_list(&Ctx { quiet: true, ..ctx.clone() }, &dir)?;
    let s = read_list(ctx, &dir)?;
    let mut n = 0;
    for (name, i) in &db::read(&ctx.dbdir) {
        if let Some(e) = s.get(name).filter(|e| has_upgrade(e, i)) {
            println!("{} {} -> {}", name, i.version, e.version);
            n += 1;
        }
    }
    if n == 0 && !ctx.quiet {
        println!("Everything is up to date.");
    }
    Ok(())
}

fn cmd_table(ctx: &Ctx) -> Res<()> {
    print!("{}", table(&summary(ctx)?, &db::read(&ctx.dbdir)));
    Ok(())
}

fn table(s: &Summary, inst: &BTreeMap<String, db::Installed>) -> String {
    let names: BTreeSet<&String> = s.keys().chain(inst.keys()).collect();
    let mut out = String::new();
    for n in names {
        let (e, i) = (s.get(n), inst.get(n));
        let state = match (i, e) {
            (None, _) => "-",
            (Some(i), Some(e)) if has_upgrade(e, i) => if i.automatic { "U" } else { "u" },
            (Some(i), _) => if i.automatic { "a" } else { "i" },
        };
        let have = i.map_or("", |i| i.version.as_str());
        let comment = e.map_or_else(|| i.map_or("", |i| i.comment.as_str()), |e| e.comment.as_str());
        out += &format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            n,
            state,
            e.map_or(have, |e| e.version.as_str()),
            have,
            e.map_or(String::new(), |e| human(e.file_size)),
            i.map_or(String::new(), |i| i.required_by.join(" ")),
            comment.replace('\t', " ")
        );
    }
    out
}

fn human(n: u64) -> String {
    let f = n as f64;
    if f >= 1e9 {
        format!("{:.1} GB", f / 1e9)
    } else if f >= 1e6 {
        format!("{:.1} MB", f / 1e6)
    } else if f >= 1e3 {
        format!("{:.0} KB", f / 1e3)
    } else {
        format!("{} B", n)
    }
}

fn cmd_search(ctx: &Ctx, words: &[String]) -> Res<()> {
    let s = summary(ctx)?;
    let inst = db::read(&ctx.dbdir);
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let mut n = 0;
    for e in s.values() {
        let hay = format!("{} {} {}", e.name, e.comment, e.description.join(" ")).to_lowercase();
        if words.iter().all(|w| hay.contains(w)) {
            let mark = if inst.contains_key(&e.name) { "i" } else { " " };
            println!("{} {:<32} {}", mark, e.pkgname, e.comment);
            n += 1;
        }
    }
    if n == 0 {
        return Err("no package matches".into());
    }
    Ok(())
}

fn cmd_info(ctx: &Ctx, names: &[String]) -> Res<()> {
    if names.is_empty() {
        return Err("info: which package?".into());
    }
    let s = summary(ctx)?;
    let inst = db::read(&ctx.dbdir);
    for (k, n) in names.iter().enumerate() {
        let e = s.get(n.as_str());
        let i = inst.get(n.as_str());
        if e.is_none() && i.is_none() {
            return Err(format!("no package {}", n));
        }
        if k > 0 {
            println!();
        }
        println!("Package:     {}", n);
        if let Some(e) = e {
            println!("Version:     {}", e.version);
        }
        match i {
            Some(i) => println!(
                "Installed:   {}{}",
                i.version,
                if i.automatic { " (as a dependency)" } else { "" }
            ),
            None => println!("Installed:   no"),
        }
        if let Some(e) = e {
            println!("Summary:     {}", e.comment);
            if !e.homepage.is_empty() {
                println!("Homepage:    {}", e.homepage);
            }
            if !e.license.is_empty() {
                println!("License:     {}", e.license);
            }
            println!("Download:    {} ({} installed)", human(e.file_size), human(e.size_pkg));
            if !e.depends.is_empty() {
                println!("Depends on:  {}", e.depends.join(", "));
            }
            println!("Description:");
            for l in &e.description {
                println!("  {}", l);
            }
        }
        if let Some(i) = i {
            if !i.required_by.is_empty() {
                println!("Needed by:   {}", i.required_by.join(", "));
            }
        }
    }
    Ok(())
}

fn cmd_list(ctx: &Ctx) -> Res<()> {
    let inst = db::read(&ctx.dbdir);
    for i in inst.values() {
        println!(
            "{}{:<32} {}",
            if i.automatic { "*" } else { " " },
            i.pkgname,
            i.comment
        );
    }
    Ok(())
}

// ---- installing ------------------------------------------------------

#[derive(Debug, Clone)]
struct Step {
    entry: Entry,
    automatic: bool,
    /// installed version it replaces
    replaces: Option<String>,
    /// bytes of the installed version's files
    old_size: u64,
}

/// What was asked for.
#[derive(Default)]
struct Asked {
    /// an older installed version of these is replaced; of another
    /// dependency only when it does not satisfy the pattern
    newest: BTreeSet<String>,
    /// not just a dependency from now on
    manual: BTreeSet<String>,
}

/// Add `name` and what it needs to `plan` (dependencies first).  A package
/// is looked at once, by name or as a dependency, whatever comes first.
fn visit(
    name: &str,
    pattern: Option<&Pattern>,
    asked: &Asked,
    s: &Summary,
    inst: &BTreeMap<String, db::Installed>,
    plan: &mut Vec<Step>,
    seen: &mut BTreeSet<String>,
) -> Res<()> {
    if seen.contains(name) {
        return Ok(());
    }
    let e = s.get(name).ok_or_else(|| match pattern {
        Some(_) => format!("dependency {} is not in the repository", name),
        None => format!("no package {} (mpkg search)", name),
    })?;
    if let Some(p) = pattern {
        if !p.matches(&e.name, &e.version) {
            return Err(format!(
                "the repository has {}, but a package needs a version matching {:?}",
                e.pkgname, p
            ));
        }
    }
    let installed = inst.get(name);
    let need = match installed {
        None => true,
        Some(i) => {
            let newer = Version::parse(&e.version) > Version::parse(&i.version);
            let ok = pattern.map(|p| p.matches(name, &i.version)).unwrap_or(true);
            !ok || (asked.newest.contains(name) && newer)
        }
    };
    seen.insert(name.to_string());
    if !need {
        return Ok(());
    }
    for d in &e.depends {
        let p = Pattern::parse(d);
        visit(&p.name.clone(), Some(&p), asked, s, inst, plan, seen)?;
    }
    plan.push(Step {
        entry: e.clone(),
        automatic: !asked.manual.contains(name) && installed.map(|i| i.automatic).unwrap_or(true),
        replaces: installed.map(|i| i.version.clone()),
        old_size: installed.map(|i| i.size).unwrap_or(0),
    });
    Ok(())
}

fn confirm(ctx: &Ctx, q: &str) -> bool {
    if ctx.yes {
        return true;
    }
    print!("{} [Y/n] ", q);
    let _ = io::stdout().flush();
    let mut line = String::new();
    if io::stdin().lock().read_line(&mut line).unwrap_or(0) == 0 {
        println!();
        return false;
    }
    let a = line.trim().to_lowercase();
    a.is_empty() || a == "y" || a == "yes"
}

/// The disk space a plan takes at its worst moment, in bytes.  Everything
/// is downloaded first; then each package replaces its old version, and its
/// download is deleted.  Per package: (still to download, download size,
/// installed size, old version's size).  File system overhead not included.
fn space_needed(steps: &[(u64, u64, u64, u64)]) -> u64 {
    let mut used: i64 = steps.iter().map(|s| s.0 as i64).sum();
    let mut most = used;
    for &(_, file, new, old) in steps {
        used += new as i64 - old as i64;
        most = most.max(used);
        used -= file as i64;
    }
    most.max(0) as u64
}

/// Free bytes on the file system of `dir`; None when df does not tell.
fn space_free(dir: &str) -> Option<u64> {
    let o = Command::new("df").args(["-kP", dir]).output().ok()?;
    parse_df(&String::from_utf8_lossy(&o.stdout))
}

/// The "available" column of `df -kP`, in bytes.
fn parse_df(out: &str) -> Option<u64> {
    let f: Vec<&str> = out.lines().nth(1)?.split_whitespace().collect();
    let kb: i64 = f.get(3)?.parse().ok()?;
    Some(kb.max(0) as u64 * 1024)
}

fn run_plan(ctx: &Ctx, plan: &[Step]) -> Res<()> {
    if plan.is_empty() {
        println!("Nothing to do.");
        return Ok(());
    }
    let dl: u64 = plan.iter().map(|p| p.entry.file_size).sum();
    let size: u64 = plan.iter().map(|p| p.entry.size_pkg).sum();
    println!(
        "{} package{} ({} to download, {} installed):",
        plan.len(),
        if plan.len() == 1 { "" } else { "s" },
        human(dl),
        human(size)
    );
    for p in plan {
        let what = match &p.replaces {
            Some(v) => format!("upgrade from {}", v),
            None if p.automatic => "dependency".to_string(),
            None => String::new(),
        };
        println!(
            "  {:<32} {}",
            p.entry.pkgname,
            if what.is_empty() { String::new() } else { format!("({})", what) }
        );
    }
    if !confirm(ctx, "Proceed?") {
        return Err("cancelled".into());
    }
    mkdirs(CACHE)?;
    // Only this plan's downloads are of use: drop what else is there (from
    // a plan that failed, or an mpkg before 0.3, which kept them all).
    let names: BTreeSet<&str> = plan.iter().map(|p| p.entry.file_name.as_str()).collect();
    clean_cache(|n| !names.contains(n));
    let good = |p: &Step| {
        fs::read(Path::new(CACHE).join(&p.entry.file_name))
            .map(|d| repo::sha256_hex(&d) == p.entry.sha256)
            .unwrap_or(false)
    };
    let steps: Vec<_> = plan
        .iter()
        .map(|p| {
            let dl = if good(p) { 0 } else { p.entry.file_size };
            (dl, p.entry.file_size, p.entry.size_pkg, p.old_size)
        })
        .collect();
    let need = space_needed(&steps);
    if let Some(free) = space_free(CACHE) {
        if need > free {
            return Err(format!(
                "not enough disk space: {} needed, {} free (nothing was changed)",
                human(need),
                human(free)
            ));
        }
    }
    // Download and check everything before changing the system.
    download(ctx, plan)?;
    let mut j = Journal { started: false, items: items(plan) };
    journal_dir().begin(&j)?;
    run_journal(ctx, &mut j)
}

fn download(ctx: &Ctx, plan: &[Step]) -> Res<()> {
    mkdirs(CACHE)?;
    for p in plan {
        let f = Path::new(CACHE).join(&p.entry.file_name);
        let good = || fs::read(&f).map(|d| repo::sha256_hex(&d) == p.entry.sha256).unwrap_or(false);
        if !good() {
            if !ctx.quiet {
                println!("Fetching {} ({})", p.entry.file_name, human(p.entry.file_size));
            }
            fetch::fetch(&ctx.repo, &p.entry.file_name, &f, ctx.quiet)?;
            if p.entry.sha256.is_empty() || !good() {
                let _ = fs::remove_file(&f);
                return Err(format!(
                    "{}: checksum mismatch: download damaged or not the signed file",
                    p.entry.file_name
                ));
            }
        }
    }
    Ok(())
}

fn items(plan: &[Step]) -> Vec<Item> {
    plan.iter()
        .map(|p| Item {
            pkgname: p.entry.pkgname.clone(),
            file_name: p.entry.file_name.clone(),
            sha256: p.entry.sha256.clone(),
            automatic: p.automatic,
            old: p.replaces.as_ref().map(|v| format!("{}-{}", p.entry.name, v)),
        })
        .collect()
}

// ---- the work itself, and finishing it after an interruption ----------

fn journal_dir() -> journal::Dir {
    journal::Dir { state: PathBuf::from(STATE), hook: PathBuf::from(RC_HOOK) }
}

/// Only one mpkg may change packages.  The lock goes when the process ends,
/// however it ends, so a journal without one is from an interrupted mpkg.
fn try_lock() -> Res<bool> {
    extern "C" {
        fn flock(fd: i32, op: i32) -> i32;
    }
    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;
    let p = Path::new(STATE).join("lock");
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&p)
        .map_err(|e| format!("{}: {}", p.display(), e))?;
    // SAFETY: f is open.
    let got = unsafe { flock(f.as_raw_fd(), LOCK_EX | LOCK_NB) } == 0;
    // closing the file would give up the lock
    std::mem::forget(f);
    Ok(got)
}

fn lock() -> Res<()> {
    mkdirs(STATE)?;
    if !try_lock()? {
        return Err("another mpkg is at work".into());
    }
    // One that was left running finishes soon, and it must not be disturbed.
    for n in 0..1200 {
        match busy() {
            None => return Ok(()),
            Some(p) if n == 0 => eprintln!("mpkg: waiting for {}, which is still running", p),
            _ => {}
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err("another package tool is still running".into())
}

fn unfinished_notice() {
    if journal_dir().exists() && try_lock().unwrap_or(false) {
        eprintln!("mpkg: an install or upgrade was interrupted: \"mpkg repair\" finishes it");
    }
}

/// Before packages are changed: take the lock, and finish what an
/// interrupted mpkg left.
fn prepare(ctx: &Ctx) -> Res<()> {
    lock()?;
    syscmd::guard()?;
    if resume(ctx)? && !ctx.quiet {
        println!("The interrupted work is done.");
    }
    Ok(())
}

fn resume(ctx: &Ctx) -> Res<bool> {
    let d = journal_dir();
    let Some(mut j) = d.read().map_err(|e| format!("{} (mpkg repair --drop gives it up)", e))? else {
        return Ok(false);
    };
    if j.items.is_empty() {
        d.end()?;
        return Ok(false);
    }
    println!(
        "An install or upgrade was interrupted at {}: finishing it ({} package{}).",
        j.items[0].pkgname,
        j.items.len(),
        if j.items.len() == 1 { "" } else { "s" }
    );
    // The downloads should all be there.  If not: the same file again, or
    // the one that took its place in the repository.
    mkdirs(CACHE)?;
    let good = |i: &Item| {
        fs::read(Path::new(CACHE).join(&i.file_name))
            .map(|d| repo::sha256_hex(&d) == i.sha256)
            .unwrap_or(false)
    };
    let missing: Vec<usize> = (0..j.items.len()).filter(|&n| !good(&j.items[n])).collect();
    if !missing.is_empty() {
        let s = summary(ctx)?;
        for n in missing {
            let i = &j.items[n];
            let name = version::split_pkgname(&i.pkgname).0;
            let e = s
                .get(name)
                .ok_or_else(|| format!("{} is not in the repository any more", i.pkgname))?;
            if e.pkgname != i.pkgname && n == 0 && j.started {
                // the entry of the one that was started goes now, as only
                // the journal knows its name
                d.restore(&j, &ctx.dbdir)?;
            }
            let i = &mut j.items[n];
            (i.pkgname, i.file_name, i.sha256) =
                (e.pkgname.clone(), e.file_name.clone(), e.sha256.clone());
            if !good(i) {
                if !ctx.quiet {
                    println!("Fetching {} ({})", e.file_name, human(e.file_size));
                }
                let f = Path::new(CACHE).join(&e.file_name);
                fetch::fetch(&ctx.repo, &e.file_name, &f, ctx.quiet)?;
                if e.sha256.is_empty() || !good(i) {
                    let _ = fs::remove_file(&f);
                    return Err(format!("{}: checksum mismatch", e.file_name));
                }
            }
        }
        d.write(&j)?;
    }
    // that of a package which was just done may still be there
    clean_cache(|f| !j.items.iter().any(|i| i.file_name == f));
    run_journal(ctx, &mut j)?;
    Ok(true)
}

/// Run pkg_admin; its output is only shown when it fails.
fn pkg_admin(args: &[&str]) -> Res<()> {
    let o = Command::new("pkg_admin")
        .args(args)
        .output()
        .map_err(|e| format!("pkg_admin: {}", e))?;
    if !o.status.success() {
        eprint!("{}", String::from_utf8_lossy(&o.stderr));
        return Err(format!("pkg_admin {} failed", args.join(" ")));
    }
    Ok(())
}

fn run_journal(ctx: &Ctx, j: &mut Journal) -> Res<()> {
    let d = journal_dir();
    while !j.items.is_empty() {
        let p = j.items[0].clone();
        let again = j.started;
        if !ctx.quiet {
            println!(
                "{} {}",
                match (again, &p.old) {
                    (true, _) => "Repairing",
                    (false, Some(_)) => "Upgrading",
                    (false, None) => "Installing",
                },
                p.pkgname
            );
        }
        if again {
            d.restore(j, &ctx.dbdir)?;
            let tgz = Path::new(CACHE).join(&p.file_name);
            let list = File::open(&tgz)
                .ok()
                .and_then(packing_list)
                .ok_or_else(|| format!("{}: no packing list", tgz.display()))?;
            let mut files = plist_files(&list);
            if let Some(old) = &p.old {
                files.extend(plist_files(&fs::read(ctx.dbdir.join(old).join("+CONTENTS")).unwrap_or_default()));
            }
            d.clear(&files, Path::new(PREFIX))?;
            // which package has which file, and which needs which
            pkg_admin(&["rebuild"])?;
            pkg_admin(&["rebuild-tree"])?;
        } else {
            d.start(j, &ctx.dbdir)?;
        }
        let f = Path::new(CACHE).join(&p.file_name);
        let mut c = Command::new("pkg_add");
        // pkg_add looks for dependencies itself: all are in the cache
        c.env("PKG_PATH", CACHE);
        if p.automatic {
            c.arg("-A");
        }
        if p.old.is_some() {
            c.arg("-U");
        }
        c.arg(&f);
        let st = if again {
            // it complains about every file of the old version that is gone
            let o = c.output().map_err(|e| format!("pkg_add: {}", e))?;
            if !o.status.success() {
                eprint!("{}", String::from_utf8_lossy(&o.stderr));
            }
            o.status
        } else {
            c.status().map_err(|e| format!("pkg_add: {}", e))?
        };
        if !st.success() {
            return Err(failed(ctx, &d, j, again, st.code().is_none()));
        }
        if again {
            if let Some(old) = p.old.as_ref().filter(|o| **o != p.pkgname) {
                let _ = fs::remove_dir_all(ctx.dbdir.join(old));
            }
            pkg_admin(&["rebuild"])?;
            pkg_admin(&["rebuild-tree"])?;
        }
        d.done(j)?;
        // Installed: the download is of no more use.
        let _ = fs::remove_file(&f);
    }
    Ok(())
}

/// pkg_add failed: is the system as it was before this package?  Then the
/// rest is given up, as the user can start again; otherwise it stays in the
/// journal.  Returns the message.
fn failed(ctx: &Ctx, d: &journal::Dir, j: &Journal, again: bool, killed: bool) -> String {
    let p = &j.items[0];
    let intact = !again
        && !killed
        && match &p.old {
            Some(old) => files_there(&ctx.dbdir.join(old)),
            None => true,
        };
    if intact && d.restore(j, &ctx.dbdir).and_then(|_| d.end()).is_ok() {
        return format!("pkg_add {} failed", p.pkgname);
    }
    format!(
        "pkg_add {} failed, and the package is incomplete now: see to the cause, then run \"mpkg repair\"",
        p.pkgname
    )
}

/// Are all files of the package with this database entry there?  (Whether
/// they were changed says nothing: that may have been the user.)
fn files_there(entry: &Path) -> bool {
    let Ok(t) = fs::read(entry.join("+CONTENTS")) else { return false };
    plist_files(&t).iter().all(|f| fs::symlink_metadata(f).is_ok())
}

/// The files in a packing list (+CONTENTS).
fn plist_files(plist: &[u8]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut cwd = PathBuf::from(PREFIX);
    let mut metadata = false;
    for l in String::from_utf8_lossy(plist).lines() {
        if let Some(d) = l.strip_prefix("@cwd ") {
            cwd = PathBuf::from(d);
        } else if l == "@ignore" {
            // the next line is one of the database's own files
            metadata = true;
        } else if !l.starts_with('@') && !l.is_empty() {
            if !metadata {
                out.push(cwd.join(l));
            }
            metadata = false;
        }
    }
    out
}

/// The packing list in a package file (a .tar.gz with it at the start).
fn packing_list(tgz: impl io::Read) -> Option<Vec<u8>> {
    let mut z = flate2::read::GzDecoder::new(tgz);
    loop {
        let mut h = [0u8; 512];
        z.read_exact(&mut h).ok()?;
        let text = |b: &[u8]| String::from_utf8_lossy(b).trim_matches(['\0', ' ']).to_string();
        let size = u64::from_str_radix(&text(&h[124..136]), 8).ok()?;
        let mut data = Vec::new();
        (&mut z).take(size.div_ceil(512) * 512).read_to_end(&mut data).ok()?;
        if text(&h[..100]) == "+CONTENTS" {
            data.truncate(size as usize);
            return Some(data);
        }
    }
}

/// A pkg_add, pkg_delete or pkg_admin at work: run by hand, or left running by an
/// mpkg that was killed (it does not have that one's lock).
fn busy() -> Option<&'static str> {
    let o = Command::new("ps").args(["-axo", "comm"]).output().ok()?;
    let t = String::from_utf8_lossy(&o.stdout);
    t.lines().find_map(pkg_tool)
}

/// The pkg_install tool a line of "ps -o comm" shows, if any: with its
/// path when it was started with it, in () when its arguments are not known.
fn pkg_tool(comm: &str) -> Option<&'static str> {
    let c = comm.trim().trim_start_matches('(').trim_end_matches(')');
    let c = c.rsplit('/').next().unwrap_or(c);
    ["pkg_add", "pkg_delete", "pkg_admin"].into_iter().find(|p| *p == c)
}

fn cmd_repair(ctx: &Ctx, args: &[String]) -> Res<()> {
    let drop = match args {
        [] => false,
        [a] if a == "--drop" => true,
        _ => return Err("repair: the only option is --drop".into()),
    };
    lock()?;
    let d = journal_dir();
    if !drop {
        if !resume(ctx)? {
            d.end()?;
            println!("Nothing to repair.");
        } else if !ctx.quiet {
            println!("Done.");
        }
        return Ok(());
    }
    if !d.exists() {
        println!("Nothing to drop.");
        return Ok(());
    }
    // A package that was started is not installed then; a damaged journal
    // does not tell which one that is.
    if let Ok(Some(j)) = d.read() {
        if j.started && !j.items.is_empty() {
            let p = &j.items[0];
            println!("{} is incomplete: not installed any more.", p.pkgname);
            for n in [Some(&p.pkgname), p.old.as_ref()].into_iter().flatten() {
                let _ = fs::remove_dir_all(ctx.dbdir.join(n));
            }
            pkg_admin(&["rebuild"])?;
            pkg_admin(&["rebuild-tree"])?;
        }
    }
    d.end()
}

fn cmd_install(ctx: &Ctx, names: &[String]) -> Res<()> {
    if names.is_empty() {
        return Err("install: which packages?".into());
    }
    prepare(ctx)?;
    let s = summary(ctx)?;
    let inst = db::read(&ctx.dbdir);
    let (mut plan, mut seen) = (Vec::new(), BTreeSet::new());
    let names_set: BTreeSet<String> = names.iter().cloned().collect();
    let asked = Asked { newest: names_set.clone(), manual: names_set };
    for n in names {
        if let Some(i) = inst.get(n.as_str()) {
            let newer = s
                .get(n.as_str())
                .map(|e| Version::parse(&e.version) > Version::parse(&i.version))
                .unwrap_or(false);
            if !newer {
                println!("{} is installed.", i.pkgname);
                if i.automatic {
                    mark_manual(&i.pkgname)?;
                }
                continue;
            }
        }
        visit(n, None, &asked, &s, &inst, &mut plan, &mut seen)?;
    }
    run_plan(ctx, &plan)
}

/// A package asked for by name is no longer just a dependency.
fn mark_manual(pkgname: &str) -> Res<()> {
    let st = Command::new("pkg_admin")
        .args(["unset", "automatic", pkgname])
        .status()
        .map_err(|e| format!("pkg_admin: {}", e))?;
    if !st.success() {
        return Err(format!("pkg_admin unset automatic {} failed", pkgname));
    }
    Ok(())
}

fn cmd_upgrade(ctx: &Ctx, names: &[String]) -> Res<()> {
    prepare(ctx)?;
    let s = summary(ctx)?;
    let inst = db::read(&ctx.dbdir);
    let targets: Vec<String> = if names.is_empty() {
        inst.keys().cloned().collect()
    } else {
        for n in names {
            if !inst.contains_key(n.as_str()) {
                return Err(format!("{} is not installed", n));
            }
        }
        names.to_vec()
    };
    run_plan(ctx, &upgrade_plan(&s, &inst, &targets, ctx.quiet)?)
}

fn upgrade_plan(s: &Summary, inst: &BTreeMap<String, db::Installed>, targets: &[String], quiet: bool) -> Res<Vec<Step>> {
    let (mut plan, mut seen) = (Vec::new(), BTreeSet::new());
    let asked = Asked { newest: targets.iter().cloned().collect(), ..Default::default() };
    for n in targets {
        if !s.contains_key(n.as_str()) {
            if !quiet {
                eprintln!("mpkg: {} is not in the repository: kept", n);
            }
            continue;
        }
        visit(n, None, &asked, s, inst, &mut plan, &mut seen)?;
    }
    Ok(plan)
}

// ---- removing --------------------------------------------------------

fn pkg_delete(pkgnames: &[String]) -> Res<()> {
    let st = Command::new("pkg_delete")
        .args(pkgnames)
        .status()
        .map_err(|e| format!("pkg_delete: {}", e))?;
    if !st.success() {
        return Err("pkg_delete failed".into());
    }
    Ok(())
}

fn cmd_remove(ctx: &Ctx, names: &[String]) -> Res<()> {
    if names.is_empty() {
        return Err("remove: which packages?".into());
    }
    prepare(ctx)?;
    let inst = db::read(&ctx.dbdir);
    let mut set: BTreeSet<String> = BTreeSet::new();
    for n in names {
        if !inst.contains_key(n.as_str()) {
            return Err(format!("{} is not installed", n));
        }
        set.insert(n.clone());
    }
    // The packages that need them (by full name in +REQUIRED_BY).
    let byfull: BTreeMap<&str, &str> = inst
        .iter()
        .map(|(n, i)| (i.pkgname.as_str(), n.as_str()))
        .collect();
    loop {
        let mut more = Vec::new();
        for n in &set {
            for r in &inst[n.as_str()].required_by {
                if let Some(rn) = byfull.get(r.as_str()) {
                    if !set.contains(*rn) {
                        more.push(rn.to_string());
                    }
                }
            }
        }
        if more.is_empty() {
            break;
        }
        if !ctx.recursive {
            return Err(format!(
                "needed by {}: remove those too, or use mpkg remove -r",
                more.join(", ")
            ));
        }
        set.extend(more);
    }
    println!("Removing:");
    for n in &set {
        println!("  {}", inst[n.as_str()].pkgname);
    }
    if !confirm(ctx, "Proceed?") {
        return Err("cancelled".into());
    }
    pkg_delete(&set.iter().map(|n| inst[n.as_str()].pkgname.clone()).collect::<Vec<_>>())?;
    let orphans = orphans(&db::read(&ctx.dbdir));
    if !orphans.is_empty() && !ctx.quiet {
        println!(
            "{} dependenc{} no longer needed (mpkg autoremove): {}",
            orphans.len(),
            if orphans.len() == 1 { "y is" } else { "ies are" },
            orphans.join(" ")
        );
    }
    Ok(())
}

/// Packages installed as dependencies that nothing needs, including the
/// ones that only such packages need.
fn orphans(inst: &BTreeMap<String, db::Installed>) -> Vec<String> {
    let mut gone: BTreeSet<String> = BTreeSet::new();
    loop {
        let more: Vec<String> = inst
            .values()
            .filter(|i| i.automatic && !gone.contains(&i.pkgname))
            .filter(|i| i.required_by.iter().all(|r| gone.contains(r) || !is_installed(inst, r)))
            .map(|i| i.pkgname.clone())
            .collect();
        if more.is_empty() {
            break;
        }
        gone.extend(more);
    }
    gone.into_iter().collect()
}

fn is_installed(inst: &BTreeMap<String, db::Installed>, pkgname: &str) -> bool {
    inst.values().any(|i| i.pkgname == pkgname)
}

fn cmd_autoremove(ctx: &Ctx) -> Res<()> {
    prepare(ctx)?;
    let o = orphans(&db::read(&ctx.dbdir));
    if o.is_empty() {
        println!("Nothing to do.");
        return Ok(());
    }
    println!("Removing dependencies nothing needs:");
    for p in &o {
        println!("  {}", p);
    }
    if !confirm(ctx, "Proceed?") {
        return Err("cancelled".into());
    }
    pkg_delete(&o)
}

/// Delete the downloads whose file name `which` accepts; how many.
fn clean_cache(which: impl Fn(&str) -> bool) -> usize {
    let mut n = 0;
    if let Ok(rd) = fs::read_dir(CACHE) {
        for e in rd.flatten() {
            if which(&e.file_name().to_string_lossy()) && fs::remove_file(e.path()).is_ok() {
                n += 1;
            }
        }
    }
    n
}

fn cmd_clean() -> Res<()> {
    lock()?;
    if journal_dir().exists() {
        return Err("an install or upgrade was interrupted and needs its downloads: \
                    \"mpkg repair\" finishes it, \"mpkg repair --drop\" gives it up".into());
    }
    syscmd::guard()?;
    let n = clean_cache(|_| true);
    println!("{} file{} removed from {}", n, if n == 1 { "" } else { "s" }, CACHE);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space() {
        assert_eq!(space_needed(&[]), 0);
        // new package: its download and its files
        assert_eq!(space_needed(&[(10, 10, 30, 0)]), 40);
        // downloaded already: the download takes no more space
        assert_eq!(space_needed(&[(0, 10, 30, 0)]), 30);
        // an upgrade to the same size: only the download
        assert_eq!(space_needed(&[(10, 10, 30, 30)]), 10);
        // the first download is gone when the second is installed
        assert_eq!(space_needed(&[(10, 10, 30, 0), (10, 10, 30, 0)]), 70);
        // smaller than before
        assert_eq!(space_needed(&[(0, 10, 5, 30)]), 0);
    }

    #[test]
    fn table_lines() {
        let s = repo::parse_summary(
            "PKGNAME=app-2\nCOMMENT=An\tapp\nFILE_SIZE=1500\n\nPKGNAME=lib-2nb1\nCOMMENT=A library\n\nPKGNAME=new-1\nCOMMENT=New\n\n",
        )
        .unwrap();
        let one = |n: &str, comment: &str, automatic, by: &[&str]| {
            let (name, version) = version::split_pkgname(n);
            (name.to_string(), db::Installed {
                pkgname: n.into(),
                version: version.into(),
                comment: comment.into(),
                automatic,
                size: 0,
                required_by: by.iter().map(|b| b.to_string()).collect(),
            })
        };
        let inst = BTreeMap::from([
            one("app-2", "old text", false, &[]),
            one("lib-2", "A library", true, &["app-2", "x-1"]),
            one("own-3", "Not in the repository", false, &[]),
        ]);
        assert_eq!(
            table(&s, &inst),
            "app\ti\t2\t2\t2 KB\t\tAn app\n\
             lib\tU\t2nb1\t2\t0 B\tapp-2 x-1\tA library\n\
             new\t-\t1\t\t0 B\t\tNew\n\
             own\ti\t3\t3\t\t\tNot in the repository\n"
        );
    }

    /// Repository: app-2 and lib-2, app needs lib>=1; installed: `inst`.
    fn plan(ask: &[&str], manual: bool, inst: &[(&str, bool)]) -> Vec<(String, bool)> {
        let s = repo::parse_summary(
            "PKGNAME=app-2\nDEPENDS=lib>=1\nFILE_NAME=app-2.tgz\n\nPKGNAME=lib-2\nFILE_NAME=lib-2.tgz\n\n",
        )
        .unwrap();
        let i: BTreeMap<String, db::Installed> = inst
            .iter()
            .map(|(n, automatic)| {
                let (name, version) = version::split_pkgname(n);
                let d = db::Installed {
                    pkgname: n.to_string(),
                    version: version.to_string(),
                    comment: String::new(),
                    automatic: *automatic,
                    size: 0,
                    required_by: vec![],
                };
                (name.to_string(), d)
            })
            .collect();
        let set: BTreeSet<String> = ask.iter().map(|n| n.to_string()).collect();
        let asked = Asked { newest: set.clone(), manual: if manual { set } else { BTreeSet::new() } };
        let (mut plan, mut seen) = (Vec::new(), BTreeSet::new());
        for n in ask {
            visit(n, None, &asked, &s, &i, &mut plan, &mut seen).unwrap();
        }
        plan.into_iter().map(|p| (p.entry.pkgname, p.automatic)).collect()
    }

    #[test]
    fn package() {
        let mut tar = Vec::new();
        for (name, data) in [("+DESC", "text"), ("+CONTENTS", "@cwd /p\n@ignore\n+DESC\nbin/a\n@comment MD5:0\nbin/b c\n")] {
            let mut h = [0u8; 512];
            h[..name.len()].copy_from_slice(name.as_bytes());
            h[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
            tar.extend(h);
            tar.extend(data.as_bytes());
            tar.resize(tar.len().div_ceil(512) * 512, 0);
        }
        let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&tar).unwrap();
        let l = packing_list(&z.finish().unwrap()[..]).unwrap();
        assert_eq!(plist_files(&l), [PathBuf::from("/p/bin/a"), PathBuf::from("/p/bin/b c")]);
        assert!(packing_list(&b"no gzip"[..]).is_none());
    }

    #[test]
    fn ps() {
        assert_eq!(pkg_tool("pkg_add "), Some("pkg_add"));
        assert_eq!(pkg_tool("/usr/sbin/pkg_delete"), Some("pkg_delete"));
        assert_eq!(pkg_tool("(pkg_delete)"), Some("pkg_delete"));
        assert_eq!(pkg_tool("pkg_info"), None);
        assert_eq!(pkg_tool("vi"), None);
    }

    #[test]
    fn intact() {
        let t = std::env::temp_dir().join(format!("mpkg-test-intact-{}", std::process::id()));
        fs::create_dir_all(t.join("bin")).unwrap();
        fs::write(t.join("bin/a"), "changed by the user").unwrap();
        let c = format!("@name a-1\n@cwd {}\n@ignore\n+BUILD_INFO\nbin/a\n@comment MD5:0\n", t.display());
        assert!(!files_there(&t));
        fs::write(t.join("+CONTENTS"), &c).unwrap();
        assert!(files_there(&t));
        fs::write(t.join("+CONTENTS"), c + "bin/b\n").unwrap();
        assert!(!files_there(&t));
        fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn plans() {
        let v = |l: &[(&str, bool)]| -> Vec<(String, bool)> {
            l.iter().map(|(n, a)| (n.to_string(), *a)).collect()
        };
        let old = [("app-1", false), ("lib-1", true)];
        // upgrade of everything: lib too, though lib-1 is enough for app
        assert_eq!(plan(&["app", "lib"], false, &old), v(&[("lib-2", true), ("app-2", false)]));
        // upgrade of app alone: lib-1 stays
        assert_eq!(plan(&["app"], false, &old), v(&[("app-2", false)]));
        // app is the newest already, lib is not
        assert_eq!(plan(&["app", "lib"], false, &[("app-2", false), ("lib-1", true)]), v(&[("lib-2", true)]));
        // install: lib is a dependency, unless it was asked for as well
        assert_eq!(plan(&["app"], true, &[]), v(&[("lib-2", true), ("app-2", false)]));
        assert_eq!(plan(&["app", "lib"], true, &[]), v(&[("lib-2", false), ("app-2", false)]));
    }

    #[test]
    fn df() {
        let o = "Filesystem 1024-blocks Used Available Capacity Mounted on\n\
                 /dev/c0d0p1 1835008 1390892 444116 75% /usr\n";
        assert_eq!(parse_df(o), Some(444116 * 1024));
        assert_eq!(parse_df("Filesystem\n/dev/x 10 12 -2 120% /\n"), Some(0));
        assert_eq!(parse_df(""), None);
    }
}
