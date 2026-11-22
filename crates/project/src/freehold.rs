//! Freehold (written by brandkit): the names of Effect's own files, and what may run on its own.
//!
//! **Names.** Freehold writes the new names and still reads the ones EffectCraft wrote, so a
//! project, template, preset, guides or shortcuts file saved by EffectCraft keeps opening. A file
//! takes a new name only when a person saves it; nothing on disk is renamed.
//!
//! | What | EffectCraft wrote, still read | Freehold writes |
//! |---|---|---|
//! | Project (JSON) | `.ecproj` | `.free-effect` |
//! | Project (XML copy) | `.ecprojx`, root element `EffectCraftProject` | `.free-effect-xml`, `FreeholdEffectProject` |
//! | Template (a ZIP) | `.ectemplate`, entry `project.ecproj` | `.free-effect-templatez`, `project.free-effect` |
//! | Animation preset | `.ecpreset`, key `effectcraftAnimationPreset` | `.free-effect-preset`, `freehold-effect.animationPreset` |
//! | Template manifest format | `effectcraft-template` | `freehold-effect.template` |
//! | Keyboard shortcuts file format (written only) | `effectcraft-shortcuts` | `freehold-effect.shortcuts` |
//! | Exported guides key (written only) | `effectcraftGuides` | `freehold-effect.guides` |
//! | MCP `_meta` auto-save key (written only) | `effectcraftAutoSave` | `freehold-effect.autoSave` |
//! | AEP working colour profile | `Rec.709 Gamma 2.4 (EffectCraft)` | `Rec.709 Gamma 2.4 (Freehold Effect)` |
//!
//! **Read-old proof.** Each old-name read asks [`reads_old`] with its own name (the old name
//! itself). In a debug build, `FH_PROOF_OFF=<name>[,<name>…]` turns that read off, so the names
//! tests can show they fail without it; a release build ignores the variable. The old names are
//! whole literals here, kept whole in the binary by [`old_name`], each allowed by name in the
//! binary guard (`tools/effectcraft.toml`).
//!
//! **What runs ([`run`]).** Expressions (JavaScript), WebAssembly effect plug-ins and the Plug-in
//! Library's packages, external effect helpers (programs), startup scripts and the ScriptUI panels
//! that reopen at start stay off in the app, the command line and the MCP server until a person
//! turns them on.

use std::path::Path;

/// A project file's extension (JSON), as Freehold writes it.
pub const PROJECT_EXTENSION: &str = "free-effect";
/// The project extension EffectCraft wrote, still opened.
pub const OLD_PROJECT_EXTENSION: &str = "ecproj";
/// An XML copy of a project (File ▸ Save a Copy As XML…), as Freehold writes it.
pub const XML_EXTENSION: &str = "free-effect-xml";
/// The XML copy's extension EffectCraft wrote, still opened.
pub const OLD_XML_EXTENSION: &str = "ecprojx";
/// A template (a stored ZIP), as Freehold writes it.
pub const TEMPLATE_EXTENSION: &str = "free-effect-templatez";
/// The template extension EffectCraft wrote, still opened.
pub const OLD_TEMPLATE_EXTENSION: &str = "ectemplate";
/// An animation preset, as Freehold writes it.
pub const PRESET_EXTENSION: &str = "free-effect-preset";
/// The preset extension EffectCraft wrote, still applied.
pub const OLD_PRESET_EXTENSION: &str = "ecpreset";

/// The XML project's root element, as Freehold writes it.
pub const XML_ROOT: &str = "FreeholdEffectProject";
/// The root element EffectCraft wrote, still read.
pub const OLD_XML_ROOT: &str = "EffectCraftProject";
/// The project entry inside a template, as Freehold writes it.
pub const TEMPLATE_PROJECT_ENTRY: &str = "project.free-effect";
/// The entry EffectCraft wrote, still read.
pub const OLD_TEMPLATE_PROJECT_ENTRY: &str = "project.ecproj";
/// The animation preset's format key (its value is the preset version), as Freehold writes it.
pub const PRESET_KEY: &str = "freehold-effect.animationPreset";
/// The key EffectCraft wrote, still read.
pub const OLD_PRESET_KEY: &str = "effectcraftAnimationPreset";
/// The exported guides' format key, as Freehold writes it (written only: guides import by content).
pub const GUIDES_KEY: &str = "freehold-effect.guides";
/// The keyboard shortcuts file's format, as Freehold writes it (written only: imports by content).
pub const SHORTCUTS_FORMAT: &str = "freehold-effect.shortcuts";
/// The MCP server's auto-save note key in `_meta` (written only).
pub const AUTOSAVE_META_KEY: &str = "freehold-effect.autoSave";
/// The AEP export's working colour profile name EffectCraft wrote, still recognised on import.
pub const OLD_AEP_PROFILE: &str = "Rec.709 Gamma 2.4 (EffectCraft)";

/// A template manifest's format id, as Freehold writes it.
pub const TEMPLATE_FORMAT: &str = "freehold-effect.template";

/// Format ids written into Effect's own JSON files: Freehold's, then EffectCraft's.
const FORMAT_IDS: [(&str, &str); 1] = [("freehold-effect.template", "effectcraft-template")];

/// An old name as a whole string, kept whole in the binary (`black_box` stops the compiler from
/// splitting a comparison with it into pieces), so the binary guard sees exactly the names that
/// are read, each allowed by name.
pub fn old_name(name: &'static str) -> &'static str {
    std::hint::black_box(name)
}

/// Whether the read of the old name `name` is on: always, except in a debug build whose
/// `FH_PROOF_OFF` lists it (the read-old proof).
pub fn reads_old(name: &str) -> bool {
    if !cfg!(debug_assertions) {
        return true;
    }
    !std::env::var("FH_PROOF_OFF").is_ok_and(|off| off.split(',').any(|n| n.trim() == name))
}

/// The id EffectCraft wrote for the format Freehold writes as `id`.
pub fn old_format_id(id: &str) -> Option<&'static str> {
    FORMAT_IDS.iter().find(|(new, _)| *new == id).map(|(_, old)| old_name(old))
}

/// Whether a file's format field, `found`, names the format Freehold writes as `id`: Freehold's
/// id, or the one EffectCraft wrote.
pub fn is_format(found: &str, id: &str) -> bool {
    found == id || old_format_id(id).is_some_and(|old| found == old && reads_old(old))
}

/// The value under `key` in a JSON object, or under EffectCraft's `old` key (read-old).
pub fn get_old_or_new<'a>(doc: &'a serde_json::Value, key: &str, old: &'static str) -> Option<&'a serde_json::Value> {
    doc.get(key).or_else(|| doc.get(old_name(old)).filter(|_| reads_old(old)))
}

fn has_extension(name: &str, ext: &str) -> bool {
    Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// `ext` (no dot) is Freehold's `new` extension, or EffectCraft's `old` one while that read is on.
fn either(ext: &str, new: &str, old: &'static str) -> bool {
    ext.eq_ignore_ascii_case(new) || (ext.eq_ignore_ascii_case(old_name(old)) && reads_old(old))
}

/// Whether the extension `ext` (no dot, any case) is a project's: JSON or XML, Freehold's or
/// EffectCraft's.
pub fn is_project_ext(ext: &str) -> bool {
    either(ext, PROJECT_EXTENSION, OLD_PROJECT_EXTENSION) || is_xml_ext(ext)
}

/// Whether `ext` is a JSON project's (not an XML copy).
pub fn is_json_project_ext(ext: &str) -> bool {
    either(ext, PROJECT_EXTENSION, OLD_PROJECT_EXTENSION)
}

/// Whether `ext` is an XML project copy's.
pub fn is_xml_ext(ext: &str) -> bool {
    either(ext, XML_EXTENSION, OLD_XML_EXTENSION)
}

/// Whether `ext` is a template's.
pub fn is_template_ext(ext: &str) -> bool {
    either(ext, TEMPLATE_EXTENSION, OLD_TEMPLATE_EXTENSION)
}

/// Whether `ext` is an animation preset's.
pub fn is_preset_ext(ext: &str) -> bool {
    either(ext, PRESET_EXTENSION, OLD_PRESET_EXTENSION)
}

fn ext_of(name: &str) -> &str {
    Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("")
}

/// Whether `name` (a file name or path) is a project by its extension: `.free-effect`,
/// `.free-effect-xml`, or EffectCraft's `.ecproj` / `.ecprojx`.
pub fn is_project_name(name: &str) -> bool {
    is_project_ext(ext_of(name))
}

/// Whether `name` is an XML project copy by its extension.
pub fn is_xml_name(name: &str) -> bool {
    is_xml_ext(ext_of(name))
}

/// Whether `name` is a template by its extension.
pub fn is_template_name(name: &str) -> bool {
    is_template_ext(ext_of(name))
}

/// Whether `name` is an animation preset by its extension.
pub fn is_preset_name(name: &str) -> bool {
    is_preset_ext(ext_of(name))
}

/// The extensions an Open Project dialog shows: Freehold's first, then EffectCraft's.
pub fn project_open_extensions() -> Vec<&'static str> {
    let mut exts = vec![PROJECT_EXTENSION, XML_EXTENSION];
    for old in [OLD_PROJECT_EXTENSION, OLD_XML_EXTENSION] {
        if reads_old(old) {
            exts.push(old_name(old));
        }
    }
    exts
}

/// The extensions a template dialog shows: Freehold's first, then EffectCraft's.
pub fn template_open_extensions() -> Vec<&'static str> {
    let mut exts = vec![TEMPLATE_EXTENSION];
    if reads_old(OLD_TEMPLATE_EXTENSION) {
        exts.push(old_name(OLD_TEMPLATE_EXTENSION));
    }
    exts
}

/// The extensions an animation preset dialog shows: Freehold's first, then EffectCraft's.
pub fn preset_open_extensions() -> Vec<&'static str> {
    let mut exts = vec![PRESET_EXTENSION];
    if reads_old(OLD_PRESET_EXTENSION) {
        exts.push(old_name(OLD_PRESET_EXTENSION));
    }
    exts
}

/// Where Save writes a project opened from `path` when that is a file EffectCraft saved: the same
/// name with Freehold's extension (`.ecproj` → `.free-effect`, `.ecprojx` → `.free-effect-xml`).
/// `None` for any other name. (The caller keeps to `path` when this name is taken, and the old file
/// is never changed.)
pub fn renamed_project_path(path: &str) -> Option<String> {
    let new = if has_extension(path, OLD_PROJECT_EXTENSION) {
        PROJECT_EXTENSION
    } else if has_extension(path, OLD_XML_EXTENSION) {
        XML_EXTENSION
    } else {
        return None;
    };
    Some(Path::new(path).with_extension(new).to_string_lossy().into_owned())
}

/// Whether `root` is an XML project's root element: Freehold's, or EffectCraft's.
pub fn is_xml_root(root: &str) -> bool {
    root == XML_ROOT || (root == old_name(OLD_XML_ROOT) && reads_old(OLD_XML_ROOT))
}

/// Whether `text` starts like an XML project (after an optional byte-order mark and spaces).
pub fn starts_like_xml_project(text: &str) -> bool {
    let t = text.trim_start_matches('\u{feff}').trim_start();
    t.starts_with(&format!("<{XML_ROOT}")) || (t.starts_with(&format!("<{}", old_name(OLD_XML_ROOT))) && reads_old(OLD_XML_ROOT))
}

/// Whether a template's ZIP entry `name` is its project: Freehold's, or EffectCraft's.
pub fn is_template_project_entry(name: &str) -> bool {
    name == TEMPLATE_PROJECT_ENTRY || (name == old_name(OLD_TEMPLATE_PROJECT_ENTRY) && reads_old(OLD_TEMPLATE_PROJECT_ENTRY))
}

/// Whether an AEP's working colour profile `name` is the one EffectCraft's AEP export wrote.
pub fn is_old_aep_profile(name: &str) -> bool {
    name == old_name(OLD_AEP_PROFILE) && reads_old(OLD_AEP_PROFILE)
}

/// What runs without a person asking at that moment: off in Freehold's app, command line and MCP
/// server until a person turns it on (FH-21: nothing in a file runs on open).
///
/// A Freehold program calls [`run::start_with_everything_off`] first, then [`run::remember_choices_in`]
/// with its settings folder: each switch's choice lives in a file of its own there, which only
/// Preferences writes ([`run::choose`]), because the interface settings can be replaced as a whole
/// by a command or a saved layout. A command line turns a switch on for one run
/// ([`run::turn_on_for_this_run`]). A library user that says nothing gets upstream's behaviour
/// (everything on), so upstream's tests run as they did.
///
/// Off means: **expressions** are not evaluated (each property keeps its keyframed value, as with
/// no expression engine); **plug-ins**: no WebAssembly effect plug-in or Plug-in Library package is
/// loaded, and no external effect helper (a program) is scanned or started, so their effects draw
/// as for a missing plug-in; **scripts**: no startup script runs and no ScriptUI panel reopens at
/// start (Run Script and opening a panel, a person's own act, still work).
pub mod run {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// One switch.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Switch {
        /// JavaScript expressions in a project.
        Expressions,
        /// WebAssembly effect plug-ins, Plug-in Library packages and external effect helpers.
        Plugins,
        /// Startup scripts and the ScriptUI panels that reopen at start.
        Scripts,
    }

    impl Switch {
        pub const ALL: [Switch; 3] = [Switch::Expressions, Switch::Plugins, Switch::Scripts];

        fn index(self) -> usize {
            self as usize
        }

        /// The choice file's name in the settings folder.
        pub fn file_name(self) -> &'static str {
            match self {
                Switch::Expressions => "expressions-allowed.txt",
                Switch::Plugins => "plug-ins-allowed.txt",
                Switch::Scripts => "startup-scripts-allowed.txt",
            }
        }

        /// The command-line flag that turns it on for one run.
        pub fn flag(self) -> &'static str {
            match self {
                Switch::Expressions => "--allow-expressions",
                Switch::Plugins => "--allow-plugins",
                Switch::Scripts => "--allow-startup-scripts",
            }
        }

        /// What a person reads in Preferences.
        pub fn label(self) -> &'static str {
            match self {
                Switch::Expressions => "Run expressions in projects",
                Switch::Plugins => "Load effect plug-ins and effect helpers",
                Switch::Scripts => "Run startup scripts and reopen script panels at start",
            }
        }
    }

    static OFF: [AtomicBool; 3] = [AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false)];
    static RAN: [AtomicUsize; 3] = [AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0)];
    static CHOICE_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

    /// What [`choose`] writes for on. Anything else in the file, or no file, means off.
    const ON: &str = "on";

    /// Every switch off for this process until a person says otherwise. The first thing a Freehold
    /// program does.
    pub fn start_with_everything_off() {
        for off in &OFF {
            off.store(true, Ordering::SeqCst);
        }
    }

    /// Turn `switch` on for this run only, as a command-line flag does. Nothing is saved.
    pub fn turn_on_for_this_run(switch: Switch) {
        OFF[switch.index()].store(false, Ordering::SeqCst);
    }

    /// The command-line flags in `args` that turn a switch on, applied and taken out of `args`.
    pub fn take_flags(args: &mut Vec<String>) {
        for s in Switch::ALL {
            let before = args.len();
            args.retain(|a| a != s.flag());
            if args.len() != before {
                turn_on_for_this_run(s);
            }
        }
    }

    /// Where the person's choices are kept (the settings folder). Applies what they say, and
    /// [`choose`] saves there from now on.
    pub fn remember_choices_in(dir: PathBuf) {
        for s in Switch::ALL {
            if read_choice(&dir.join(s.file_name())) {
                OFF[s.index()].store(false, Ordering::SeqCst);
            }
        }
        *CHOICE_DIR.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(dir);
    }

    fn read_choice(path: &Path) -> bool {
        std::fs::read_to_string(path).is_ok_and(|text| text.trim() == ON)
    }

    /// Whether `switch` is on now.
    pub fn allowed(switch: Switch) -> bool {
        !OFF[switch.index()].load(Ordering::SeqCst)
    }

    /// A person's choice, from Preferences. Takes effect at once (a plug-in already loaded stays
    /// until the program ends). An error means the choice holds for this run but wasn't saved.
    pub fn choose(switch: Switch, on: bool) -> std::io::Result<()> {
        OFF[switch.index()].store(!on, Ordering::SeqCst);
        let dir = CHOICE_DIR.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        match dir {
            Some(dir) => std::fs::write(dir.join(switch.file_name()), if on { "on\n" } else { "off\n" }),
            None => Ok(()),
        }
    }

    /// Something under `switch` ran (an expression evaluated, a plug-in module loaded, a helper
    /// started, a startup script or panel run). For the tests that count it.
    pub fn note_ran(switch: Switch) {
        RAN[switch.index()].fetch_add(1, Ordering::SeqCst);
    }

    /// How many times something under `switch` ran in this process.
    pub fn times_ran(switch: Switch) -> usize {
        RAN[switch.index()].load(Ordering::SeqCst)
    }

    /// The message a refused action gives.
    pub fn refusal(switch: Switch) -> String {
        format!("{} is off in this build until you turn it on (Settings ▸ Scripting & Expressions, or {} for one run)", switch.label(), switch.flag())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_old_and_new() {
        for p in ["a.free-effect", "A.FREE-EFFECT", "/x/b c.free-effect-xml", r"C:\Jobs\a.ecproj", "Shot.ECPROJX"] {
            assert!(is_project_name(p), "{p}");
        }
        for p in ["a.mp4", "free-effect", "a.free-effect.mov", "a.free-effect-templatez", "a.free-effect-preset", ""] {
            assert!(!is_project_name(p), "{p}");
        }
        assert!(is_xml_name("a.free-effect-xml") && is_xml_name("a.ecprojx") && !is_xml_name("a.free-effect"));
        assert!(is_template_name("Promo.free-effect-templatez") && is_template_name("Old.ECTEMPLATE"));
        assert!(is_preset_name("Zoom.free-effect-preset") && is_preset_name("Old.ecpreset"));
        assert_eq!(project_open_extensions().first(), Some(&PROJECT_EXTENSION));
        assert_eq!(renamed_project_path("/a/Promo.ecproj").as_deref(), Some("/a/Promo.free-effect"));
        assert_eq!(renamed_project_path("/a/Promo.ecprojx").as_deref(), Some("/a/Promo.free-effect-xml"));
        assert_eq!(renamed_project_path("/a/Promo.free-effect"), None);
    }

    #[test]
    fn ids_and_keys_old_and_new() {
        for (new, old) in FORMAT_IDS {
            assert!(is_format(new, new) && is_format(old, new), "{new}");
            assert!(!new.contains("effectcraft"));
        }
        assert!(is_xml_root(XML_ROOT) && is_xml_root(OLD_XML_ROOT) && !is_xml_root("Other"));
        assert!(starts_like_xml_project("\u{feff} <EffectCraftProject>") && starts_like_xml_project("<FreeholdEffectProject encoding=\"json\">"));
        assert!(is_template_project_entry("project.free-effect") && is_template_project_entry("project.ecproj"));
        let doc = serde_json::json!({"effectcraftAnimationPreset": 1});
        assert_eq!(get_old_or_new(&doc, PRESET_KEY, OLD_PRESET_KEY).and_then(serde_json::Value::as_u64), Some(1));
    }
}
