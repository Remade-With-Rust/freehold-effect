//! Freehold: the files an effect reads by a path a parameter holds (Apply Color LUT's and Color
//! Grading's `.cube` files, OCIO File Transform's file, an OCIO config and the files its search
//! path names, Tracked Shape Matte's shape file) are read only from this computer's own drives.
//! Upstream read whatever path the parameter held, so a received project naming
//! `\\host\share\look.cube` made the app contact that SMB server when it rendered, which can hand
//! the server the person's Windows credential hash. Now a network path (`\\host\share\…`,
//! `\\?\UNC\…`, `//host/…` on Windows, an NT path `\??\…`, a device path) is never opened, looked
//! for or listed, whoever set it; a mapped drive letter counts as this computer's. Projects carry the `.cube`
//! text itself (the engine embeds it when it saves), so a shared project needs no LUT file.
//! Written by brandkit.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static RECORD: AtomicBool = AtomicBool::new(false);
static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether the text `raw` names a file on another computer or a device, read the same way on every
/// OS (an old project may come from Windows), `/` and `\` alike: `\\host\share`, `//host/share`,
/// `\\?\UNC\…`, `\\.\…`, `\\?\GLOBALROOT\…`, any NT path (`\??\…`, `/??/…`, even `\??\C:\…`:
/// Windows hands it to the kernel unchanged, so `\??\UNC\host\share` reaches the network),
/// `file://host/…`, and a reserved device name (`NUL`, `COM1`). A verbatim drive path (`\\?\C:\…`)
/// is this computer's. craft-docpath's check on the text, plus the prefixes it reads differently
/// (`\\host\share\..\x` is `Invalid` there, and a network path here). No file system call is made.
pub fn remote(raw: &str) -> bool {
    [raw, raw.trim()].into_iter().any(remote_text)
}

fn remote_text(s: &str) -> bool {
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        // `\\?\C:\…` (only `\` there: Windows doesn't normalise a verbatim path)
        let b = rest.as_bytes();
        return !(b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\');
    }
    let flat = s.replace('/', "\\");
    flat.starts_with(r"\\") || flat == r"\??" || flat.starts_with(r"\??\") || matches!(craft_docpath::classify(s), craft_docpath::PathKind::Network | craft_docpath::PathKind::Device)
}

/// Whether `path` is on this computer: on Windows a drive path (a relative one is taken from the
/// working directory) or a verbatim drive path (`\\?\C:\…`), never `\\host\share`, `\\?\UNC\…`,
/// `\??\…` or a device path ([`remote`]), checked on the text before std reads it and again on the
/// absolute path std makes of it. Elsewhere every path is (a network share is a local mount
/// there). No file system call is made.
pub fn local(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let raw = path.to_string_lossy();
        // the text std opens: `\??\UNC\host\share\x` has no std prefix, so std::path::absolute
        // makes `C:\??\UNC\…` of it (a drive path), while the open hands the raw text to Windows
        if remote(&raw) || [&*raw, raw.trim()].into_iter().any(|s| craft_docpath::classify(s) != craft_docpath::PathKind::Local) {
            return false;
        }
        // and std's own reading: a relative or rooted path lands on the working directory's drive,
        // which may be a share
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
        return Err(refused());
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

fn refused() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::PermissionDenied, "a file on another computer is never opened")
}

/// The metadata of the file at `p` when it is on this computer ([`local`]); a network path is never
/// looked at (the Plug-in Library's local catalog and the modules it names).
pub fn metadata(p: &Path) -> std::io::Result<std::fs::Metadata> {
    if !local(p) {
        return Err(refused());
    }
    note(p);
    std::fs::metadata(p)
}

/// The bytes of the file at `p` when it is on this computer ([`local`]); a network path is never
/// opened (the Plug-in Library's local catalog and the modules it names).
pub fn read(p: &Path) -> std::io::Result<Vec<u8>> {
    if !local(p) {
        return Err(refused());
    }
    note(p);
    std::fs::read(p)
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
