//! A location read by walking its folders (doc/fsch_core.md#how-a-location-is-read): every folder
//! listed, by several threads at once, into a new tree. The way for any folder the system can list:
//! a network share (each listing waits on the network, so more threads wait at once), a drive that
//! is not NTFS, a folder on a Mac. A listing gives size and time with the names, at no cost.
//!
//! Links and junctions are listed and never walked into (a junction may point back up the tree).
//! What the location leaves out (`$RECYCLE.BIN`, `node_modules`, `*.tmp`, `@Recently-Snapshot/`,
//! `photos/cache`: `Exclude`) is left out with all it holds.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crossbeam_channel::unbounded;
use regex::Regex;

use crate::error::{Result, conflict, not_found};
use crate::tree::{FLAG_DIR, FLAG_LINK, FLAG_STAT, Tree};
use crate::util::ms_of;

/// what a location leaves out, as a person writes it, `/` and `\` alike (doc/fsch_core.md#locations):
///
/// ```text
/// node_modules            a file or a folder of this name, wherever it stands
/// *.tmp   ~$*             a name matched by wildcards (* any run of characters, ? one)
/// @Recently-Snapshot/     a folder of this name (a separator at the end: folders only)
/// photos/cache            a path under the location (a separator inside: from the location down;
/// /@Recycle/              a separator before it: at the top of the location, however deep the location
///                         itself stands; * does not cross a separator, ** does)
/// Z:\@Recycle             the location's own path written whole (for_location): the same as /@Recycle;
///                         a path outside the location leaves nothing out
/// ```
///
/// What is left out is left out with all it holds. Case is ignored.
#[derive(Clone, Default)]
pub struct Exclude {
    rule_list: Vec<ExcludeRule>,
    is_path_read: bool,
}

#[derive(Clone)]
struct ExcludeRule {
    is_dir_only: bool,
    /// matched against the path under the location (else against the name)
    is_path: bool,
    plain: Option<String>,
    pattern: Option<Regex>,
}

impl Exclude {
    /// the rules of a location: a line written as a whole path under the location's own (`Z:\@Recycle`
    /// of `Z:\`) is read from the location down; one of another place is left aside
    pub fn for_location(list: &[String], root: &str) -> Exclude {
        let root_key = root.replace('\\', "/").trim_end_matches('/').to_lowercase();
        let line_list: Vec<String> = list
            .iter()
            .filter_map(|said| {
                let text = said.trim().replace('\\', "/");
                let is_whole = text.starts_with("//") || (text.len() >= 2 && text.as_bytes()[1] == b':' && text.as_bytes()[0].is_ascii_alphabetic());
                if !is_whole {
                    return Some(said.clone());
                }
                let lower = text.to_lowercase();
                let rest = lower.strip_prefix(&root_key).filter(|rest| rest.is_empty() || rest.starts_with('/'))?;
                // the line as written, its case kept, after the location's own path
                let kept = &text[text.len() - rest.len()..];
                (!kept.trim_matches('/').is_empty()).then(|| format!("/{}", kept.trim_start_matches('/')))
            })
            .collect();
        Exclude::new(&line_list)
    }

    pub fn new(list: &[String]) -> Exclude {
        let mut out = Exclude::default();
        for said in list.iter().map(|one| one.trim()).filter(|one| !one.is_empty()) {
            let mut text: String = said.replace('\\', "/");
            let is_dir_only = text.ends_with('/');
            let text_trimmed = text.trim_end_matches('/').to_string();
            let is_path = text_trimmed.contains('/');
            text = text_trimmed.trim_start_matches('/').to_string();
            if text.is_empty() {
                continue;
            }
            let lower = text.to_lowercase();
            let rule = if text.contains('*') || text.contains('?') {
                let body = if is_path { path_glob_regex_text(&text) } else { glob_regex_text(&text) };
                match Regex::new(&format!("(?i)^{body}$")) {
                    Ok(pattern) => ExcludeRule { is_dir_only, is_path, plain: None, pattern: Some(pattern) },
                    Err(_) => continue,
                }
            } else {
                ExcludeRule { is_dir_only, is_path, plain: Some(lower), pattern: None }
            };
            out.is_path_read |= is_path;
            out.rule_list.push(rule);
        }
        out
    }

    /// whether a rule reads the path under the location (else the name alone is enough)
    pub fn is_path_read(&self) -> bool {
        self.is_path_read
    }

    /// whether an entry is left out: its name, its path under the location (`a/b/name`, separators
    /// `/`; "" when no rule reads it), whether it is a folder
    pub fn is_out(&self, name: &str, rel: &str, is_dir: bool) -> bool {
        if self.rule_list.is_empty() {
            return false;
        }
        let name_lower = name.to_lowercase();
        let rel_lower = if self.is_path_read { rel.to_lowercase() } else { String::new() };
        self.rule_list.iter().any(|rule| {
            if rule.is_dir_only && !is_dir {
                return false;
            }
            let (said, said_lower) = if rule.is_path { (rel, rel_lower.as_str()) } else { (name, name_lower.as_str()) };
            match (&rule.plain, &rule.pattern) {
                (Some(plain), _) => said_lower == plain,
                (_, Some(pattern)) => pattern.is_match(said),
                _ => false,
            }
        })
    }
}

/// a path under a location joined with a name (`/` between)
pub fn rel_join(rel: &str, name: &str) -> String {
    if rel.is_empty() { name.to_string() } else { format!("{rel}/{name}") }
}

/// a wildcard pattern of a path: `*` and `?` within a part, `**` across parts
fn path_glob_regex_text(pattern: &str) -> String {
    let mut out = String::new();
    let char_list: Vec<char> = pattern.chars().collect();
    let mut at = 0;
    while at < char_list.len() {
        match char_list[at] {
            '*' if char_list.get(at + 1) == Some(&'*') => {
                out.push_str(".*");
                at += 1;
            }
            '*' => out.push_str("[^/]*"),
            '?' => out.push_str("[^/]"),
            one => out.push_str(&regex::escape(&one.to_string())),
        }
        at += 1;
    }
    out
}

/// a wildcard pattern (`*` any run of characters, `?` one) as the text of a regular expression
pub fn glob_regex_text(pattern: &str) -> String {
    let mut out = String::new();
    for one in pattern.chars() {
        match one {
            '*' => out.push_str(".*"),
            '?' => out.push('.'),
            _ => out.push_str(&regex::escape(&one.to_string())),
        }
    }
    out
}

pub struct WalkOption {
    pub exclude: Exclude,
    pub thread_count: usize,
    /// set: the walk stops (the location removed, scanned again)
    pub cancel: Arc<AtomicBool>,
    /// how many entries were read so far
    pub progress: Arc<AtomicU64>,
}

impl WalkOption {
    pub fn new(exclude: Exclude, thread_count: usize) -> WalkOption {
        WalkOption { exclude, thread_count: thread_count.max(1), cancel: Arc::new(AtomicBool::new(false)), progress: Arc::new(AtomicU64::new(0)) }
    }
}

pub struct Child {
    pub name: String,
    pub flags: u8,
    pub size: u64,
    pub mtime: i64,
}

/// what a listing says of one entry
pub fn child_of(name: String, meta: &std::fs::Metadata) -> Child {
    let file_type = meta.file_type();
    let is_link = file_type.is_symlink();
    let is_dir = meta.is_dir() || (is_link && link_is_dir(meta));
    let mut flags = FLAG_STAT;
    if is_dir {
        flags |= FLAG_DIR;
    }
    if is_link {
        flags |= FLAG_LINK;
    }
    Child { name, flags, size: if is_dir { 0 } else { meta.len() }, mtime: meta.modified().map(ms_of).unwrap_or(0) }
}

#[cfg(windows)]
fn link_is_dir(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x10 != 0
}

#[cfg(not(windows))]
fn link_is_dir(_meta: &std::fs::Metadata) -> bool {
    false
}

/// what one folder holds (`rel`: its path under the location): its entries, what is left out left
/// out. A folder that cannot be listed (no permission, gone meanwhile) holds nothing
pub fn list_dir(path: &Path, rel: &str, exclude: &Exclude) -> std::io::Result<Vec<Child>> {
    let mut out = Vec::new();
    for item in std::fs::read_dir(path)? {
        let Ok(item) = item else { continue };
        let name = item.file_name().to_string_lossy().to_string();
        // on Windows the listing holds what metadata answers; elsewhere it is read for each, links not followed
        let meta = match item.metadata() {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        let child = child_of(name, &meta);
        let child_rel = if exclude.is_path_read() { rel_join(rel, &child.name) } else { String::new() };
        if exclude.is_out(&child.name, &child_rel, child.flags & FLAG_DIR != 0) {
            continue;
        }
        out.push(child);
    }
    Ok(out)
}

/// a whole location walked: a new tree
pub fn walk(root: &str, sep: char, option: &WalkOption) -> Result<Tree> {
    let mut tree = Tree::new(root, sep);
    let root_path = PathBuf::from(&tree.root);
    let meta = std::fs::metadata(&root_path).map_err(|error| not_found(format!("{} cannot be read: {error}", tree.root)))?;
    if !meta.is_dir() {
        return Err(not_found(format!("{} is no folder", tree.root)));
    }
    tree.stat_set(0, 0, meta.modified().map(ms_of).unwrap_or(0));
    walk_under(&mut tree, 0, root_path, "", option)?;
    Ok(tree)
}

/// what a folder of a tree holds walked and added under it (a folder that appeared while watched);
/// `rel`: its path under the location
pub fn walk_under(tree: &mut Tree, at: u32, path: PathBuf, rel: &str, option: &WalkOption) -> Result<()> {
    let (job_send, job_take) = unbounded::<(u32, PathBuf, String)>();
    let (done_send, done_take) = unbounded::<(u32, PathBuf, String, std::io::Result<Vec<Child>>)>();
    let mut worker_list = Vec::new();
    for _ in 0..option.thread_count {
        let (job_take, done_send) = (job_take.clone(), done_send.clone());
        let exclude = option.exclude.clone();
        let cancel = Arc::clone(&option.cancel);
        worker_list.push(std::thread::spawn(move || {
            while let Ok((index, path, rel)) = job_take.recv() {
                let said = if cancel.load(Ordering::Relaxed) { Ok(Vec::new()) } else { list_dir(&path, &rel, &exclude) };
                if done_send.send((index, path, rel, said)).is_err() {
                    break;
                }
            }
        }));
    }
    drop(done_send);
    let mut pending = 1usize;
    job_send.send((at, path, rel.to_string())).ok();
    let is_rel_kept = option.exclude.is_path_read();
    while pending > 0 {
        let Ok((index, path, rel, said)) = done_take.recv() else { break };
        pending -= 1;
        if option.cancel.load(Ordering::Relaxed) {
            continue;
        }
        let Ok(child_list) = said else { continue };
        option.progress.fetch_add(child_list.len() as u64, Ordering::Relaxed);
        for child in child_list {
            let is_walked = child.flags & FLAG_DIR != 0 && child.flags & FLAG_LINK == 0;
            let child_path = if is_walked { Some(path.join(&child.name)) } else { None };
            let child_index = tree.add(index, &child.name, child.flags, child.size, child.mtime);
            if let Some(child_path) = child_path {
                pending += 1;
                let child_rel = if is_rel_kept { rel_join(&rel, &child.name) } else { String::new() };
                job_send.send((child_index, child_path, child_rel)).ok();
            }
        }
    }
    drop(job_send);
    for worker in worker_list {
        let _ = worker.join();
    }
    if option.cancel.load(Ordering::Relaxed) {
        return Err(conflict("the walk was stopped"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_read_slash_and_backslash_alike() {
        let exclude = Exclude::new(&["@RecycleBin/".into(), "photos\\cache".into(), "docs/**/tmp".into(), "~$*".into()]);
        assert!(exclude.is_out("@RecycleBin", "@RecycleBin", true));
        assert!(exclude.is_out("@recyclebin", "share/@recyclebin", true), "wherever it stands, its case ignored");
        assert!(!exclude.is_out("@RecycleBin", "@RecycleBin", false), "a file of that name is no folder");
        assert!(exclude.is_out("cache", "photos/cache", true));
        assert!(!exclude.is_out("cache", "old/photos/cache", true), "a path is from the location down");
        assert!(exclude.is_out("tmp", "docs/a/b/tmp", false));
        assert!(exclude.is_out("~$report.docx", "x/~$report.docx", false));
        let top = Exclude::new(&["/@Recently-Snapshot/".into(), "\\@Recycle\\".into()]);
        assert!(top.is_out("@Recently-Snapshot", "@Recently-Snapshot", true), "a separator before: at the top of the location");
        assert!(!top.is_out("@Recently-Snapshot", "media/@Recently-Snapshot", true), "not deeper");
        assert!(top.is_out("@recycle", "@recycle", true));
        assert!(!top.is_out("@Recycle", "@Recycle", false), "a separator after: folders only");
        let whole = Exclude::for_location(&["Z:\\@Recycle".into(), "z:/media/cache/".into(), "Y:\\other".into(), "Z:\\".into()], "Z:\\");
        assert!(whole.is_out("@Recycle", "@Recycle", true), "the location's own path written whole");
        assert!(whole.is_out("cache", "media/cache", true));
        assert!(!whole.is_out("other", "other", true), "a path of another place leaves nothing out");
        let share = Exclude::for_location(&["\\\\192.168.1.4\\Data\\@Recycle".into()], "\\\\192.168.1.4\\Data");
        assert!(share.is_out("@Recycle", "@Recycle", true));
        let wild = Exclude::new(&["photos/*/thumbs".into()]);
        assert!(wild.is_out("thumbs", "photos/2026/thumbs", true));
        assert!(!wild.is_out("thumbs", "photos/2026/a/thumbs", true), "* does not cross a separator");
    }

    #[test]
    fn walks_and_excludes() {
        let dir = std::env::temp_dir().join(format!("fsch-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
        std::fs::write(dir.join("a/b/c.txt"), "hello").unwrap();
        std::fs::write(dir.join("a/skip.tmp"), "").unwrap();
        std::fs::create_dir_all(dir.join("@Recently-Snapshot/x")).unwrap();
        std::fs::write(dir.join("a/@Recently-Snapshot"), "a file of that name stays").unwrap();
        std::fs::create_dir_all(dir.join("a/cache/deep")).unwrap();
        std::fs::create_dir_all(dir.join("b/cache")).unwrap();
        let option = WalkOption::new(Exclude::new(&["node_modules".into(), "*.TMP".into(), "@Recently-Snapshot\\".into(), "\\a\\cache".into()]), 3);
        let tree = walk(&dir.to_string_lossy(), '/', &option).unwrap();
        assert!(tree.find(&["@Recently-Snapshot"]).is_none(), "a folder left out");
        assert!(tree.find(&["a", "@Recently-Snapshot"]).is_some(), "a file of the name of a folder left out stays");
        assert!(tree.find(&["a", "cache"]).is_none(), "a path under the location left out");
        assert!(tree.find(&["b", "cache"]).is_some(), "the same name elsewhere stays");
        assert_eq!(tree.count(), 6);
        let file = tree.find(&["a", "b", "c.txt"]).unwrap();
        assert_eq!(tree.entry(file).size, 5);
        assert!(tree.entry(file).mtime > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
