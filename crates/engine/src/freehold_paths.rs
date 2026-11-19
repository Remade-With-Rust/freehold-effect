//! Freehold: no absolute paths in the files a project travels in (the user's rule, 2026-11-18).
//! Upstream stored every footage, sequence frame and proxy path as the absolute path it was
//! imported from (and, after an open, even the relative ones), so a shared project carried the
//! sender's folders and Windows user name. Now, as in Freehold Film, Texture and Material:
//!
//! - a file inside the project's folder is stored relative to the project (`Footage/take 1.mov`);
//! - a file anywhere else is stored as its file name only (`take 1.mov`): no folders, drive or user;
//! - in memory the paths stay absolute, so everything that reads footage works as before;
//! - each PC keeps a private **link cache** in Freehold Effect's app-data folder (`data/link-cache.json`,
//!   never in a project, Freehold Material's format: `"<project>|<key>": "<absolute path>"`). Footage
//!   has no fingerprint, so its entries are keyed by item (`item:<id>/<name>`, `proxy:<id>/<name>`):
//!   two clips with the same name from different folders stay apart. Saves and Relink Missing
//!   Footage fill it, so the author's own PC reopens silently. It holds files on this PC's drives
//!   only, never a network path;
//! - on another PC, what is found neither in the cache nor beside the project is missing, and when a
//!   person opened the project (the Open dialog, Recent, a dropped file, the app started with the
//!   project) Relink Missing Footage asks once for a folder, whose tree is searched for every
//!   missing file by name (upstream's `file.relinkFootage`); what it relinks goes into the cache.
//!   **Agents never ask:** over MCP the open reply lists what is missing and nothing reads or writes
//!   the cache; the app's control channel opens silently, shows no dialog and teaches the cache
//!   nothing;
//! - an old project's absolute path still opens when it is a file on a local drive (never a network
//!   `\\host\share` path: nothing on another computer is asked about), and the next save strips it
//!   (`reads_old("footage-path:absolute")`).
//!
//! Also by the rule: an effect's `.cube` LUT (Apply Color LUT, Color Grading), OCIO File Transform
//! file and Tracked Shape Matte data travel as their text, so a shared project needs no LUT file;
//! an OCIO config keeps its place by the rule for footage (its search path names files beside it),
//! found beside the project or through the cache (`ocio:<name>`), never on another computer (and
//! effects never open a network path at all: `effectcraft_effects::freehold_files`). The Render
//! Queue doesn't store the last render's path; an output inside the project's folder is stored
//! relative (resolved as upstream: Settings ▸ Export ▸ Default Output Folder, else the project's
//! folder), one elsewhere as its file-name template (this PC remembers the folder:
//! `output:<item>:<module>`); storage overflow folders outside the project move to this PC's cache
//! (`overflow:<n>`). Auto-Save copies beside the project or in a custom folder are stored relative to
//! themselves and cached per copy; ones in the app's own folder (untitled projects, MCP) keep their
//! paths, since they never travel. Written by brandkit.

use std::path::{Path, PathBuf};

use effectcraft_effects::freehold_files::{self, FileParam};
use effectcraft_project::{Footage, GroupKind, ItemId, ItemKind, Node, Project, PropGroup, Value};
use serde_json::{Value as Json, json};

/// The read-old gate for absolute paths in an old project.
pub const OLD_ABSOLUTE: &str = "footage-path:absolute";

/// How `source` (an absolute path in memory, a stored name, or a `file:` URL) is stored in a file
/// saved at `owner` (`None`: no folder to be relative to).
pub fn stored(owner: Option<&str>, source: &str) -> String {
    if source.is_empty() {
        return String::new();
    }
    if is_file_url(source) {
        return match craft_docpath::resolve(source, None) {
            Ok(p) => stored(owner, &p.to_string_lossy()),
            Err(_) => leaf(source),
        };
    }
    if source.contains("://") {
        return source.to_string();
    }
    let path = Path::new(source);
    if rooted(source) {
        if let Some(inside) = inside(owner, path) {
            return inside;
        }
        return leaf(source);
    }
    if safe_relative(path) { slashes(path) } else { leaf(source) }
}

/// `path` relative to the folder of the file at `owner`, when it is inside it.
fn inside(owner: Option<&str>, path: &Path) -> Option<String> {
    let owner = absolute_of(owner?);
    let folder = owner.parent()?;
    let rel = path.strip_prefix(folder).ok()?;
    (!rel.as_os_str().is_empty() && safe_relative(rel)).then(|| slashes(rel))
}

fn is_file_url(source: &str) -> bool {
    source.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:"))
}

/// `C:` or `C:\...` read on any OS.
fn has_drive(source: &str) -> bool {
    let b = source.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// An absolute path, a rooted one (`\x`, `/x`) or a drive path, read on any OS.
fn rooted(source: &str) -> bool {
    let p = Path::new(source);
    p.is_absolute() || p.has_root() || has_drive(source) || source.starts_with(['/', '\\'])
}

/// A path to another computer (`\\host\share`, `//host/share`, `\\?\UNC\…`) or a device path.
pub fn network(source: &str) -> bool {
    let s = source.replace('/', "\\");
    // a verbatim drive path (`\\?\C:\…`) is this computer's
    if let Some(rest) = s.strip_prefix("\\\\?\\") {
        let b = rest.as_bytes();
        return !(b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':');
    }
    s.starts_with("\\\\")
}

/// A path's last part, whichever separator it was written with (an old project may come from another OS).
pub fn leaf(source: &str) -> String {
    let name = source.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or(source);
    name.rsplit(':').next().unwrap_or(name).to_string()
}

/// Only plain names below the folder: no root, drive, `..`, `:` (drive-relative and stream names) or `\` (a
/// Windows path read on another OS).
fn safe_relative(path: &Path) -> bool {
    use std::path::Component;
    path.components().all(|c| match c {
        Component::Normal(part) => !part.to_string_lossy().contains([':', '\\']),
        Component::CurDir => true,
        _ => false,
    }) && path.components().any(|c| matches!(c, Component::Normal(_)))
}

fn slashes(path: &Path) -> String {
    use std::path::Component;
    path.components().filter_map(|c| if let Component::Normal(part) = c { Some(part.to_string_lossy().into_owned()) } else { None }).collect::<Vec<_>>().join("/")
}

fn absolute_of(path: &str) -> PathBuf {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path))
    }
    #[cfg(target_arch = "wasm32")]
    {
        PathBuf::from(path)
    }
}

fn text(path: &Path) -> String {
    path.display().to_string()
}

/// A local absolute path: on Windows a drive path, never a network (`\\host\share`) or device path.
pub fn local_absolute(path: &str) -> bool {
    !network(path) && Path::new(path).is_absolute() && freehold_files::local(Path::new(path))
}

/// A folder setting (overflow folder) as a file at `owner` stores it: relative when it is inside the
/// project's folder, else not at all (it stays in this PC's link cache).
fn stored_folder(owner: Option<&str>, dir: &str) -> Option<String> {
    let dir = dir.trim();
    if dir.is_empty() {
        return None;
    }
    if !rooted(dir) {
        return safe_relative(Path::new(dir)).then(|| slashes(Path::new(dir)));
    }
    inside(owner, Path::new(dir))
}

/// A render output (path or template) as a file at `owner` stores it: relative inside the project's
/// folder, else its file-name template.
fn stored_output(owner: Option<&str>, out: &str) -> String {
    if out.trim().is_empty() || !rooted(out) {
        return out.to_string();
    }
    inside(owner, Path::new(out)).unwrap_or_else(|| leaf(out))
}

/// Visit every effect parameter of `g` that names a file, with its kind and its values (the static
/// one and each keyframe's).
fn walk_params(g: &mut PropGroup, effect: Option<&str>, rel: &str, f: &mut dyn FnMut(FileParam, &mut String)) {
    for c in &mut g.children {
        match c {
            Node::Group(sub) => {
                if let GroupKind::Effect { effect } = &sub.kind {
                    let e = effect.clone();
                    walk_params(sub, Some(&e), "", f);
                } else if effect.is_some() {
                    let r = format!("{rel}{}/", sub.match_id);
                    walk_params(sub, effect, &r, f);
                } else {
                    walk_params(sub, None, "", f);
                }
            }
            Node::Prop(p) => {
                let Some(e) = effect else { continue };
                let Some(kind) = freehold_files::file_param(e, &format!("{rel}{}", p.match_id)) else { continue };
                if let Value::Str(s) = &mut p.value {
                    f(kind, s);
                }
                for k in &mut p.keys {
                    if let Value::Str(s) = &mut k.value {
                        f(kind, s);
                    }
                }
            }
        }
    }
}

fn has_file_params(g: &PropGroup, effect: Option<&str>, rel: &str) -> bool {
    g.children.iter().any(|c| match c {
        Node::Group(sub) => match &sub.kind {
            GroupKind::Effect { effect } => has_file_params(sub, Some(effect), ""),
            _ if effect.is_some() => has_file_params(sub, effect, &format!("{rel}{}/", sub.match_id)),
            _ => has_file_params(sub, None, ""),
        },
        Node::Prop(p) => effect.is_some_and(|e| freehold_files::file_param(e, &format!("{rel}{}", p.match_id)).is_some()),
    })
}

/// Every effect parameter of `p` that names a file (only the comps that have one are copied).
fn each_param(p: &mut Project, f: &mut dyn FnMut(FileParam, &mut String)) {
    for item in p.items.values_mut() {
        let ItemKind::Comp(c) = &mut item.kind else { continue };
        if !c.layers.iter().any(|l| has_file_params(&l.props, None, "")) {
            continue;
        }
        let c = std::sync::Arc::make_mut(c);
        for layer in c.layers.iter_mut_where(|l| has_file_params(&l.props, None, "")) {
            walk_params(&mut layer.props, None, "", f);
        }
    }
}

/// A file parameter's value as a file at `owner` stores it: a LUT, OCIO file transform or shape file
/// on this PC as its text; otherwise (and an OCIO config always) its path by the rule for footage.
fn stored_param(owner: Option<&str>, kind: FileParam, value: &str) -> String {
    if value.trim().is_empty() || freehold_files::is_inline(kind, value) {
        return value.to_string();
    }
    match freehold_files::embedded(kind, value) {
        Some(text) => text,
        None => stored(owner, value.trim()),
    }
}

fn store_footage(f: &mut Footage, owner: Option<&str>) {
    f.path = stored(owner, &f.path);
    for s in &mut f.sequence {
        *s = stored(owner, s);
    }
}

/// `project` as it is written into a file at `owner` (`None`: a file with no folder).
pub fn for_file(project: &Project, owner: Option<&str>) -> Project {
    // the web build's footage paths are the browser's virtual names, never a host folder
    if cfg!(target_arch = "wasm32") {
        return project.clone();
    }
    let mut p = project.clone();
    for item in p.items.values_mut() {
        if let ItemKind::Footage(f) = &mut item.kind {
            store_footage(f, owner);
        }
        if let Some(px) = &mut item.proxy {
            store_footage(&mut px.footage, owner);
        }
    }
    for it in &mut p.render_queue {
        it.last_output = None;
        it.output.output = stored_output(owner, &it.output.output);
        for m in &mut it.extra_outputs {
            m.output = stored_output(owner, &m.output);
        }
    }
    for m in &mut p.render_templates.output_modules {
        m.output = stored_output(owner, &m.output);
    }
    p.render_prefs.overflow_folders = p.render_prefs.overflow_folders.iter().filter_map(|d| stored_folder(owner, d)).collect();
    each_param(&mut p, &mut |kind, v| *v = stored_param(owner, kind, v));
    p
}

/// The project file's JSON for a file at `owner`, by Freehold's rule; this PC's link cache learns
/// where the files outside the project are.
pub fn file_json(project: &Project, view: &effectcraft_project::SavedView, compact: bool, owner: &str) -> Result<String, effectcraft_project::ProjectError> {
    remember(project, owner);
    for_file(project, Some(owner)).to_file_json_with_view(view, compact)
}

/// An auto-save copy's JSON at `path`: relative to the copy itself and cached per copy; a copy in the
/// app's own folder `app_dir` (untitled projects, MCP) keeps its paths, since it never travels.
pub fn autosave_json(project: &Project, path: &Path, app_dir: Option<&Path>) -> String {
    if cfg!(target_arch = "wasm32") || app_dir.is_some_and(|d| path.starts_with(d)) {
        return project.to_json_compact();
    }
    let owner = text(path);
    remember(project, &owner);
    for_file(project, Some(&owner)).to_json_compact()
}

/// An animation preset's effect `g`, written into the preset file at `owner`: its LUT, OCIO file
/// transform and shape files travel as their text, other files by name.
pub fn for_preset(g: &mut PropGroup, owner: &str) {
    if cfg!(target_arch = "wasm32") {
        return;
    }
    let GroupKind::Effect { effect } = &g.kind else { return };
    let effect = effect.clone();
    walk_params(g, Some(&effect), "", &mut |kind, v| *v = stored_param(Some(owner), kind, v));
}

/// One property an animation preset saves at `path` (`effects/<effect id>[#n]/<param>`), by the
/// same rule as [`for_preset`].
pub fn preset_prop(path: &str, p: &mut effectcraft_project::Property, owner: &str) {
    if cfg!(target_arch = "wasm32") {
        return;
    }
    let Some((seg, param)) = path.strip_prefix("effects/").and_then(|r| r.split_once('/')) else { return };
    let effect = seg.rsplit_once('#').map_or(seg, |(m, _)| m);
    let Some(kind) = freehold_files::file_param(effect, param) else { return };
    if let Value::Str(s) = &mut p.value {
        *s = stored_param(Some(owner), kind, s);
    }
    for k in &mut p.keys {
        if let Value::Str(s) = &mut k.value {
            *s = stored_param(Some(owner), kind, s);
        }
    }
}

/// Collect Files: each proxy's files are copied into `<folder>/(Footage)/(Proxies)` (numbered when
/// names repeat) through `write`, and the collected project points at the copies; a proxy whose
/// file can't be read is left out of the collected project. Returns (files copied, errors).
pub fn collect_proxies(services: &dyn crate::Services, proj: &mut Project, folder: &str, write: &mut dyn FnMut(&str, &[u8]) -> Result<(), String>) -> (usize, Vec<String>) {
    let dir = format!("{folder}/(Footage)/(Proxies)");
    let mut used = std::collections::HashSet::new();
    let (mut copied, mut errors) = (0, vec![]);
    for item in proj.items.values_mut() {
        let Some(px) = &mut item.proxy else { continue };
        let f = &mut px.footage;
        let files: Vec<String> = if f.sequence.is_empty() { vec![f.path.clone()] } else { f.sequence.clone() };
        if files.iter().all(|x| x.trim().is_empty()) {
            continue;
        }
        let mut new = vec![];
        for src in &files {
            let file = leaf(src);
            let mut name = file.clone();
            let mut k = 2;
            while !used.insert(name.clone()) {
                name = format!("{k}_{file}");
                k += 1;
            }
            let dst = format!("{dir}/{name}");
            #[cfg(not(target_arch = "wasm32"))]
            let _ = std::fs::create_dir_all(&dir);
            match services.read_file(src).map_err(|e| e.to_string()).and_then(|b| write(&dst, &b)) {
                Ok(()) => {
                    copied += 1;
                    new.push(dst);
                }
                Err(e) => {
                    errors.push(format!("{src}: {e} (the proxy is left out of the collected project)"));
                    new.clear();
                    break;
                }
            }
        }
        if new.is_empty() {
            item.proxy = None;
        } else if f.sequence.is_empty() {
            f.path = new.pop().unwrap_or_default();
        } else {
            f.path = new[0].clone();
            f.sequence = new;
        }
    }
    (copied, errors)
}

/// What an open found out about the project's files.
#[derive(Debug, Default)]
pub struct Opened {
    /// Footage (and proxies) found neither in the link cache nor beside the project: (item, stored).
    pub missing: Vec<(ItemId, String)>,
    /// Effect files (LUT, OCIO) not found: stored names.
    pub missing_files: Vec<String>,
}

impl Opened {
    /// The `missingFiles` of an open's reply.
    pub fn json(&self) -> Json {
        let mut v: Vec<Json> = self.missing.iter().map(|(item, stored)| json!({"item": item.0, "stored": stored})).collect();
        v.extend(self.missing_files.iter().map(|f| json!({"effectFile": f})));
        Json::Array(v)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use crate::{Services, Session};
    use std::cell::Cell;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    type Cache = serde_json::Map<String, Json>;

    static CACHE_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
    /// One reader or writer of a cache file at a time in this process.
    static CACHE_LOCK: Mutex<()> = Mutex::new(());
    static AGENT_PROCESS: AtomicBool = AtomicBool::new(false);
    thread_local! {
        static AGENT_HERE: Cell<bool> = const { Cell::new(false) };
    }

    /// Set by the command line for its agent channel (MCP): the whole process.
    pub fn set_agent_process(on: bool) {
        AGENT_PROCESS.store(on, Ordering::SeqCst);
    }

    /// Whether this process is an agent channel (MCP): it never reads or writes the link cache.
    pub fn agent_process() -> bool {
        AGENT_PROCESS.load(Ordering::SeqCst)
    }

    /// Whether the command running on this thread came from an agent (MCP, the app's control channel).
    pub fn agent_channel() -> bool {
        agent_process() || AGENT_HERE.with(Cell::get)
    }

    /// Runs `f` as an agent's request on this thread (the app's control channel): an open it makes
    /// asks nobody and nothing it does teaches the link cache.
    pub fn as_agent<T>(f: impl FnOnce() -> T) -> T {
        struct Restore(bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                AGENT_HERE.with(|a| a.set(self.0));
            }
        }
        let _restore = Restore(AGENT_HERE.with(|a| a.replace(true)));
        f()
    }

    /// Where this PC's link cache lives: Freehold Effect's app-data folder (tests point it elsewhere
    /// with [`set_link_cache_file`]).
    pub fn link_cache_file() -> Option<PathBuf> {
        if let Some(p) = CACHE_FILE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone() {
            return Some(p);
        }
        if cfg!(test) {
            return None;
        }
        let base = if cfg!(windows) {
            std::env::var_os("APPDATA").map(PathBuf::from)
        } else if cfg!(target_os = "macos") {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Application Support"))
        } else {
            std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
        }?;
        Some(base.join("Freehold Effect").join("data").join("link-cache.json"))
    }

    /// Points the link cache at `file` (`None`: back to the app-data folder). For tests.
    pub fn set_link_cache_file(file: Option<PathBuf>) {
        *CACHE_FILE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = file;
    }

    /// The link cache that serves the document at `document`: the file a test pointed it at; for a
    /// document in the temp folder, a cache of this process's own in the temp folder (so the test
    /// suites' throwaway projects behave as on the author's PC without ever reaching the person's
    /// app-data cache); otherwise [`link_cache_file`].
    fn cache_file_for(document: &str) -> Option<PathBuf> {
        if let Some(p) = CACHE_FILE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone() {
            return Some(p);
        }
        let temp = std::env::temp_dir();
        let real = std::fs::canonicalize(&temp).unwrap_or_else(|_| temp.clone());
        let doc = absolute_of(document);
        if doc.starts_with(&temp) || doc.starts_with(&real) {
            return Some(temp.join(format!("freehold-effect-link-cache-{}.json", std::process::id())));
        }
        link_cache_file()
    }

    fn key(document: &str, k: &str) -> String {
        format!("{}|{k}", text(&absolute_of(document)))
    }

    fn read_cache(file: &Path) -> Cache {
        std::fs::read(file).ok().and_then(|b| serde_json::from_slice::<Json>(&b).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
    }

    /// Writes `cache` (temporary file, then rename), leaving out the entries of auto-save copies
    /// that are gone (each copy has its own entries, and old copies are rotated away).
    fn write_cache(file: &Path, mut cache: Cache) {
        cache.retain(|k, _| {
            let document = Path::new(k.rsplit_once('|').map_or(k.as_str(), |(d, _)| d));
            let auto_save = document.parent().and_then(Path::file_name).is_some_and(|n| n == crate::autosave::AUTOSAVE_FOLDER);
            !auto_save || document.is_file()
        });
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let Ok(bytes) = serde_json::to_vec_pretty(&Json::Object(cache)) else { return };
        let tmp = file.with_extension(format!("json.{}.tmp", std::process::id()));
        if std::fs::write(&tmp, &bytes).is_ok() && std::fs::rename(&tmp, file).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Changes this PC's cache for the document at `owner`: removes the keys `drop` selects, then
    /// sets `put`.
    fn update(owner: &str, drop: &dyn Fn(&str) -> bool, put: Vec<(String, String)>) {
        let Some(file) = cache_file_for(owner) else { return };
        let _one = CACHE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut cache = read_cache(&file);
        let before = cache.clone();
        let prefix = key(owner, "");
        cache.retain(|k, _| !k.strip_prefix(&prefix).is_some_and(drop));
        for (k, path) in put {
            cache.insert(key(owner, &k), Json::String(path));
        }
        if cache != before {
            write_cache(&file, cache);
        }
    }

    /// This PC's cache entries for the document at `document` (key without the document part).
    fn entries_of(document: &str) -> Cache {
        let Some(file) = cache_file_for(document) else { return Cache::new() };
        let _one = CACHE_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let prefix = key(document, "");
        read_cache(&file).into_iter().filter_map(|(k, v)| k.strip_prefix(&prefix).map(|k| (k.to_string(), v))).collect()
    }

    /// A footage item's first file (a sequence's first frame).
    fn first(f: &Footage) -> &str {
        f.sequence.first().map_or(f.path.as_str(), String::as_str)
    }

    /// The cache entry for footage `f` of item `id` (`what`: `item` or `proxy`) saved at `owner`,
    /// when it is a file outside the project on this PC's drives.
    fn footage_entry(owner: &str, what: &str, id: ItemId, f: &Footage) -> Option<(String, String)> {
        let path = first(f);
        if !local_absolute(path) || inside(Some(owner), Path::new(path)).is_some() || !Path::new(path).is_file() {
            return None;
        }
        Some((format!("{what}:{}/{}", id.0, leaf(path)), path.to_string()))
    }

    /// Remembers, on this PC only, where the files of `project` saved at `owner` are. Not for agents.
    pub fn remember(project: &Project, owner: &str) {
        if agent_channel() || owner.is_empty() {
            return;
        }
        let mut put = vec![];
        let mut items = std::collections::HashSet::new();
        for item in project.items.values() {
            items.insert(item.id.0);
            if let ItemKind::Footage(f) = &item.kind {
                put.extend(footage_entry(owner, "item", item.id, f));
            }
            if let Some(px) = &item.proxy {
                put.extend(footage_entry(owner, "proxy", item.id, &px.footage));
            }
        }
        let mut configs = project.clone();
        each_param(&mut configs, &mut |kind, v| {
            if kind == FileParam::OcioConfig && local_absolute(v) && inside(Some(owner), Path::new(v.as_str())).is_none() && Path::new(v.as_str()).is_file() {
                put.push((format!("ocio:{}", leaf(v)), v.clone()));
            }
        });
        for it in &project.render_queue {
            for (n, m) in it.output_modules().enumerate() {
                if rooted(&m.output) && !network(&m.output) && inside(Some(owner), Path::new(&m.output)).is_none() {
                    put.push((format!("output:{}:{n}", it.id), m.output.clone()));
                }
            }
        }
        let mut n = 0;
        for d in &project.render_prefs.overflow_folders {
            if rooted(d) && !network(d) && stored_folder(Some(owner), d).is_none() {
                n += 1;
                put.push((format!("overflow:{n}"), d.clone()));
            }
        }
        // an item's or output's old entry goes when it is stored by name no more
        let drop = move |k: &str| {
            let id = |rest: &str| rest.split(['/', ':']).next().and_then(|i| i.parse::<u64>().ok());
            k.strip_prefix("item:").or_else(|| k.strip_prefix("proxy:")).and_then(id).is_some_and(|i| items.contains(&i)) || k.starts_with("output:") || k.starts_with("overflow:")
        };
        update(owner, &drop, put);
    }

    /// Remembers the footage the person relinked for item `id` of the project at `owner`. Not for
    /// agents (the caller says whether a person asked: a relink finishes on a later frame).
    pub fn remember_footage(owner: Option<&str>, id: ItemId, f: &Footage) {
        let Some(owner) = owner.filter(|o| !o.is_empty()) else { return };
        if agent_process() {
            return;
        }
        let entry = footage_entry(owner, "item", id, f);
        let prefix = format!("item:{}/", id.0);
        update(owner, &move |k| k.starts_with(&prefix), entry.into_iter().collect());
    }

    enum Found {
        /// Leave the path as it is (a URL, an old local absolute path that is there).
        Keep,
        /// Found here.
        At(String),
        /// Not found: held here in memory.
        Missing(String),
    }

    /// Where the file stored as `raw` in the document at `document` is: an old absolute path on a
    /// local drive that is there; this PC's cache entry `key` (local files only); the stored name
    /// beside the project; else missing, held at the last place this PC knew, the old file's own
    /// path (never a network path), or the place beside the project. Nothing on another computer
    /// is asked about.
    fn find(raw: &str, document: &Path, key: Option<&str>, cache: &Cache, services: &dyn Services) -> (Found, String) {
        let raw = raw.trim();
        if raw.is_empty() || (raw.contains("://") && !is_file_url(raw)) {
            return (Found::Keep, String::new());
        }
        let local = if is_file_url(raw) { craft_docpath::resolve(raw, None).ok().map(|p| text(&p)).unwrap_or_else(|| leaf(raw)) } else { raw.to_string() };
        let old = rooted(&local);
        if old && effectcraft_project::freehold::reads_old(OLD_ABSOLUTE) && local_absolute(&local) && services.exists(&local) {
            return (Found::Keep, String::new());
        }
        let doc = text(document);
        let name = stored(Some(&doc), &local);
        let cached = key.and_then(|k| cache.get(k)).and_then(Json::as_str).filter(|p| local_absolute(p)).map(str::to_string);
        if let Some(c) = &cached
            && services.exists(c)
        {
            return (Found::At(c.clone()), name);
        }
        let mut beside = document.parent().map(Path::to_path_buf).unwrap_or_default();
        beside.extend(name.split('/'));
        let beside = text(&beside);
        if services.exists(&beside) {
            return (Found::At(beside), name);
        }
        let held_old = (old && !network(&local) && effectcraft_project::freehold::reads_old(OLD_ABSOLUTE)).then_some(local);
        (Found::Missing(cached.or(held_old).unwrap_or(beside)), name)
    }

    /// Footage `f` of item `id`: its files found and held absolute; whether it is missing, with its
    /// stored name.
    fn open_footage(f: &mut Footage, what: &str, id: ItemId, document: &Path, cache: &Cache, services: &dyn Services) -> Option<String> {
        if f.path.trim().is_empty() && f.sequence.is_empty() {
            return None;
        }
        let first = first(f).to_string();
        let k = format!("{what}:{}/{}", id.0, leaf(&first));
        let (found, name) = find(&first, document, Some(&k), cache, services);
        let (at, missing) = match found {
            Found::Keep => return None,
            Found::At(p) => (p, false),
            Found::Missing(p) => (p, true),
        };
        if f.sequence.is_empty() {
            f.path = at;
        } else {
            // a sequence's frames sit together: each by its own name in the first frame's folder
            let dir = Path::new(&at).parent().map(Path::to_path_buf).unwrap_or_default();
            let was_first = f.path == first;
            for s in &mut f.sequence {
                *s = text(&dir.join(leaf(s)));
            }
            f.path = if was_first || f.path.is_empty() { f.sequence[0].clone() } else { text(&dir.join(leaf(&f.path))) };
        }
        if missing {
            f.missing = true;
        } else {
            f.missing = false;
        }
        missing.then_some(name)
    }

    /// On open (and New Project from Template, Import Project, an Essential Graphics template):
    /// finds every footage, proxy and effect file the project at `document` names, silently, and
    /// holds the in-memory paths absolute. Never reads the link cache in an agent process (MCP).
    /// Missing footage is marked missing. Outputs and overflow folders this PC remembers come back.
    pub fn open_document(project: &mut Project, document: &str, services: &dyn Services) -> Opened {
        let mut out = Opened::default();
        let doc = absolute_of(document);
        let cache = if agent_process() { Cache::new() } else { entries_of(document) };
        for item in project.items.values_mut() {
            let id = item.id;
            if let ItemKind::Footage(f) = &mut item.kind
                && let Some(name) = open_footage(f, "item", id, &doc, &cache, services)
            {
                out.missing.push((id, name));
            }
            if let Some(px) = &mut item.proxy {
                let _ = open_footage(&mut px.footage, "proxy", id, &doc, &cache, services);
            }
        }
        let mut missing_files = vec![];
        each_param(project, &mut |kind, v| {
            if v.trim().is_empty() || freehold_files::is_inline(kind, v) {
                return;
            }
            let k = (kind == FileParam::OcioConfig).then(|| format!("ocio:{}", leaf(v)));
            match find(v, &doc, k.as_deref(), &cache, services) {
                (Found::Keep, _) => {}
                (Found::At(p), _) => *v = p,
                (Found::Missing(p), name) => {
                    missing_files.push(name);
                    *v = p;
                }
            }
        });
        out.missing_files = missing_files;
        let folder = doc.parent().map(Path::to_path_buf).unwrap_or_default();
        for it in &mut project.render_queue {
            let id = it.id;
            let modules = std::iter::once(&mut it.output).chain(it.extra_outputs.iter_mut());
            for (n, m) in modules.enumerate() {
                if let Some(c) = cache.get(&format!("output:{id}:{n}")).and_then(Json::as_str)
                    && !rooted(&m.output)
                    && leaf(c) == leaf(&m.output)
                {
                    m.output = c.to_string();
                }
            }
        }
        let prefs = &mut project.render_prefs.overflow_folders;
        for d in prefs.iter_mut() {
            if !rooted(d) {
                *d = text(&folder.join(slashes(Path::new(d.as_str()))));
            }
        }
        let mut n = 1;
        while let Some(c) = cache.get(&format!("overflow:{n}")).and_then(Json::as_str) {
            if !prefs.iter().any(|d| d == c) {
                prefs.push(c.to_string());
            }
            n += 1;
        }
        out
    }

    /// After an open by a person (not an agent) with missing footage: Relink Missing Footage asks
    /// once for a folder (the desktop app; headless sessions ignore it).
    pub fn ask_if_missing(s: &mut Session, opened: &Opened) {
        if opened.missing.is_empty() || agent_channel() {
            return;
        }
        s.events.push(crate::Event::Frontend { command: ASK.into(), params: json!({"missing": opened.missing.len()}) });
    }
}

/// The frontend command an open by a person sends when footage is missing.
pub const ASK: &str = "freehold.relinkMissing";

#[cfg(target_arch = "wasm32")]
mod web {
    use super::*;
    pub fn set_agent_process(_: bool) {}
    pub fn agent_process() -> bool {
        false
    }
    pub fn agent_channel() -> bool {
        false
    }
    pub fn as_agent<T>(f: impl FnOnce() -> T) -> T {
        f()
    }
    pub fn remember(_: &Project, _: &str) {}
    pub fn remember_footage(_: Option<&str>, _: ItemId, _: &Footage) {}
    /// The web build's footage paths are the browser's virtual names: nothing to find.
    pub fn open_document(_: &mut Project, _: &str, _: &dyn crate::Services) -> Opened {
        Opened::default()
    }
    pub fn ask_if_missing(_: &mut crate::Session, _: &Opened) {}
}

#[cfg(target_arch = "wasm32")]
pub use web::*;
