//! Freehold: the files an effect reads by a path a parameter holds (Apply Color LUT's and Color
//! Grading's `.cube` files, OCIO File Transform's file, an OCIO config and the files its search
//! path names, Tracked Shape Matte's shape file) are read only from this computer's own drives.
//! Upstream read whatever path the parameter held, so a received project naming
//! `\\host\share\look.cube` made the app contact that SMB server when it rendered, which can hand
//! the server the person's Windows credential hash. Now a network path (`\\host\share\…`,
//! `\\?\UNC\…`, `//host/…` on Windows, a device path) is never opened, looked for or listed,
//! whoever set it; a mapped drive letter counts as this computer's. Projects carry the `.cube`
//! text itself (the engine embeds it when it saves), so a shared project needs no LUT file.
//! Written by brandkit.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static RECORD: AtomicBool = AtomicBool::new(false);
static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether `path` is on this computer: on Windows a drive path (a relative one is taken from the
/// working directory), never `\\host\share`, `\\?\UNC\…` or a device path. Elsewhere every path
/// is (a network share is a local mount there). No file system call is made.
pub fn local(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        matches!(abs.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        true
    }
}

fn note(path: &Path) {
    if RECORD.load(Ordering::SeqCst) {
        SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(path.display().to_string());
    }
}

/// The text of the file at `path` when it is on this computer ([`local`]); a network path is never
/// opened.
pub fn read_text(path: &str) -> Option<String> {
    read_text_io(Path::new(path.trim())).ok()
}

/// [`read_text`] with the reason it failed.
pub fn read_text_io(p: &Path) -> std::io::Result<String> {
    if p.as_os_str().is_empty() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no file named"));
    }
    if !local(p) {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "a file on another computer is never opened"));
    }
    note(p);
    std::fs::read_to_string(p)
}

/// Whether there is something at `path` on this computer ([`local`]); a network path is never
/// looked for.
pub fn exists(path: &Path) -> bool {
    if !local(path) {
        return false;
    }
    note(path);
    path.exists()
}

/// Tests: from now on (`true`), every path an effect opens or looks for is recorded; `false` stops.
pub fn record(on: bool) {
    RECORD.store(on, Ordering::SeqCst);
}

/// Tests: the paths recorded since [`record`] was turned on (and then cleared).
pub fn take_seen() -> Vec<String> {
    std::mem::take(&mut *SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

/// Which file a parameter names, by effect id and parameter id (`group/param`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileParam {
    /// A `.cube` LUT: the project carries its text.
    Cube,
    /// An OCIO File Transform source (.cube/.3dl/.cc/.ccc/.cdl/…): the project carries its text
    /// when that text reads back on its own, else its name.
    OcioFile,
    /// Tracked Shape Matte's shape data: the project carries the JSON.
    Shapes,
    /// An OCIO config (`.ocio`): its search path names other files beside it, so the project keeps
    /// the config's place by the rule for footage (relative inside the project, else by name).
    OcioConfig,
}

/// The effect parameters that name a file.
pub const FILE_PARAMS: &[(&str, &str, FileParam)] = &[
    ("ec.utility.applylut", "lut", FileParam::Cube),
    ("ec.color.lumetri", "basicCorrection/inputLutFile", FileParam::Cube),
    ("ec.color.lumetri", "creative/lookFile", FileParam::Cube),
    ("ec.color.ociofile", "file", FileParam::OcioFile),
    ("ec.obsolete.mochashape", "shapeData", FileParam::Shapes),
    ("ec.color.ociocolorspace", "configFile", FileParam::OcioConfig),
    ("ec.color.ociodisplay", "configFile", FileParam::OcioConfig),
];

/// What parameter `param` of effect `effect` names, if it names a file.
pub fn file_param(effect: &str, param: &str) -> Option<FileParam> {
    FILE_PARAMS.iter().find(|(e, p, _)| *e == effect && *p == param).map(|(_, _, k)| *k)
}

/// Whether `value` is the file's contents rather than a path (as the effect itself tells them apart).
pub fn is_inline(kind: FileParam, value: &str) -> bool {
    match kind {
        FileParam::Shapes => value.trim_start().starts_with(['{', '[']),
        FileParam::OcioConfig => value.contains('\n'),
        FileParam::Cube | FileParam::OcioFile => value.trim().contains('\n'),
    }
}

/// The contents a project carries for a parameter of kind `kind` holding the path `value`: the
/// file's text when it is on this computer and reads back on its own as that parameter's file;
/// `None` (keep the path, stored by the rule for footage) otherwise, and always for an OCIO config.
pub fn embedded(kind: FileParam, value: &str) -> Option<String> {
    if value.trim().is_empty() || is_inline(kind, value) || kind == FileParam::OcioConfig {
        return None;
    }
    let text = read_text(value)?;
    if !is_inline(kind, &text) {
        return None;
    }
    let reads = match kind {
        FileParam::Cube => crate::utility::load_lut(&text).is_some(),
        FileParam::OcioFile => crate::ocio::load_file(&text).is_some(),
        FileParam::Shapes => !text.trim().is_empty(),
        FileParam::OcioConfig => false,
    };
    reads.then_some(text)
}
