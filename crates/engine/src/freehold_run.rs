//! Freehold (written by brandkit): Settings ▸ Scripting & Expressions ▸ "What runs on its own".
//!
//! The switches live in `effectcraft_project::freehold::run`, and each choice in a file of its own
//! in the settings folder. The three settings rows mirror them: a person's change in Settings is
//! saved as their choice ([`sync_choices`]); when settings load, the rows show what is in force
//! ([`reflect`]), whatever a settings file says. Scripts can't change them
//! (`Scripting::same_permissions`).

use effectcraft_project::freehold::run::{self, Switch};

use crate::prefs::Prefs;

fn rows(p: &Prefs) -> [(Switch, bool); 3] {
    [
        (Switch::Expressions, p.scripting.run_expressions),
        (Switch::Plugins, p.scripting.load_plugins),
        (Switch::Scripts, p.scripting.run_startup_scripts),
    ]
}

/// The rows show what is in force now.
pub(crate) fn reflect(p: &mut Prefs) {
    p.scripting.run_expressions = run::allowed(Switch::Expressions);
    p.scripting.load_plugins = run::allowed(Switch::Plugins);
    p.scripting.run_startup_scripts = run::allowed(Switch::Scripts);
}

/// A row a person changed (`before` → `after`) becomes their choice.
pub(crate) fn sync_choices(before: &Prefs, after: &Prefs) {
    for ((switch, was), (_, now)) in rows(before).into_iter().zip(rows(after)) {
        if was != now
            && let Err(e) = run::choose(switch, now)
        {
            log::warn!("{}: the choice holds for this run but wasn't saved: {e}", switch.file_name());
        }
    }
}

/// Startup or shutdown scripts: run while the switch is on (each script run is counted),
/// otherwise nothing runs and the result says why.
pub(crate) fn scripts_or_refuse(run: impl FnOnce() -> serde_json::Value) -> crate::Result<serde_json::Value> {
    if !run::allowed(Switch::Scripts) {
        return Ok(serde_json::json!({"ran": [], "waiting": [], "failed": [], "off": run::refusal(Switch::Scripts)}));
    }
    let out = run();
    out["ran"].as_array().into_iter().flatten().for_each(|_| run::note_ran(Switch::Scripts));
    Ok(out)
}

/// No program: what upstream's download code would start (the system `curl`), never reached in
/// Freehold, which downloads nothing (FH-21); starting it fails if it ever were.
pub(crate) const NO_DOWNLOADER: &str = "";
