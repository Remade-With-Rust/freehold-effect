//! Freehold's names in Effect's own files (written by brandkit): files EffectCraft wrote still
//! open, a file Freehold writes carries only Freehold's names, and an old project saved again comes
//! out under the new name, beside the old file, which stays as it was.
//!
//! The read-old proofs run these tests with `FH_PROOF_OFF=<old name>` (a debug build) and expect the
//! test that covers that read to fail.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use effectcraft_engine::Session;
use effectcraft_engine::project::freehold as names;
use serde_json::{Value, json};

/// A project EffectCraft 0.22.0 saved (upstream's own fixture, written by its released CLI).
const OLD_PROJECT: &[u8] = include_bytes!("../src/tests/fixtures/object-matte-0.22.ecproj");

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("freehold-effect-names-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, p.clone()).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

/// What no file Freehold writes may name.
fn assert_no_old_names(what: &str, bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    for old in ["effectcraft", "ecproj", "ectemplate", "ecpreset"] {
        assert!(!text.contains(old), "{what} names {old}");
    }
}

/// A comp with one Essential Graphics control, as upstream's template tests build it.
fn card(s: &mut Session) -> u64 {
    run(s, "comp.new", json!({"name": "Card", "width": 64, "height": 64, "frameRate": 30, "duration": 2}));
    let card = s.active_comp_id().unwrap().0;
    let solid = run(s, "layer.newSolid", json!({"name": "BG", "color": "#ffffff"}))["layer"].as_u64().unwrap();
    run(s, "essential.addProperty", json!({"layer": solid, "path": "transform/opacity"}));
    run(s, "essential.setName", json!({"name": "Lower Card"}));
    card
}

#[test]
fn a_project_effectcraft_saved_opens_and_save_writes_it_beside_under_the_new_name() {
    let d = dir("project");
    let old = d.join("Matte.ecproj");
    std::fs::write(&old, OLD_PROJECT).unwrap();
    let mut s = Session::default();
    run(&mut s, "file.open", json!({"path": old.to_string_lossy()}));
    let comps = s.project.items.values().filter(|i| matches!(i.kind, effectcraft_engine::project::ItemKind::Comp(_))).count();
    assert!(comps > 0, "the old project's comps opened");
    let r = run(&mut s, "file.save", json!({}));
    let new = d.join("Matte.free-effect");
    assert_eq!(r["path"].as_str().map(std::path::PathBuf::from), Some(new.clone()), "Save writes beside, under the new extension");
    assert_eq!(std::fs::read(&old).unwrap(), OLD_PROJECT, "the file EffectCraft saved is left as it was");
    // The fixture's own footage is a file named `effectcraft-3430-subject.mp4`: the person's data.
    let saved = String::from_utf8(std::fs::read(&new).unwrap()).unwrap().replace("effectcraft-3430-subject", "footage");
    assert_no_old_names("a project saved again", saved.as_bytes());
    // The window and the next Save follow the new file.
    assert_eq!(s.path.as_deref().map(std::path::PathBuf::from), Some(new));
}

#[test]
fn the_old_project_extension_is_still_a_project() {
    // File ▸ Import of a project merges it as a project (not as footage), by its extension.
    let d = dir("import");
    let old = d.join("Matte.ecproj");
    std::fs::write(&old, OLD_PROJECT).unwrap();
    let mut s = Session::default();
    let before = s.project.items.len();
    let r = run(&mut s, "file.import", json!({"paths": [old.to_string_lossy()]}));
    assert!(s.project.items.len() > before + 1, "the old project's items came in as a project: {r}");
    assert!(names::is_project_name("a.ecproj") && names::is_project_name("a.ecprojx"));
    assert!(names::project_open_extensions().contains(&"ecproj"));
}

#[test]
fn an_xml_copy_effectcraft_wrote_opens() {
    let d = dir("xml");
    let mut s = Session::default();
    run(&mut s, "comp.new", json!({"name": "X", "width": 32, "height": 32, "duration": 1}));
    let new = d.join("Copy.free-effect-xml");
    run(&mut s, "file.saveCopyAsXml", json!({"path": new.to_string_lossy()}));
    let text = std::fs::read_to_string(&new).unwrap();
    assert!(text.contains("<FreeholdEffectProject"), "Freehold writes its own root element");
    assert_no_old_names("an XML copy", text.as_bytes());
    // The same copy as EffectCraft wrote it.
    let old = d.join("Copy.ecprojx");
    std::fs::write(&old, text.replace("FreeholdEffectProject", "EffectCraftProject")).unwrap();
    let mut o = Session::default();
    run(&mut o, "file.open", json!({"path": old.to_string_lossy()}));
    assert!(o.project.items.values().any(|i| i.name == "X"), "the XML copy EffectCraft wrote opens");
}

#[test]
fn a_template_effectcraft_wrote_imports() {
    let d = dir("template");
    let mut s = Session::default();
    let comp = card(&mut s);
    let new = d.join("Card.free-effect-templatez");
    run(&mut s, "essential.exportTemplate", json!({"comp": comp, "path": new.to_string_lossy()}));
    let bytes = std::fs::read(&new).unwrap();
    let entries = effectcraft_lottie::zip::read_stored(&bytes);
    let manifest: Value = serde_json::from_slice(&entries.iter().find(|(k, _)| k == "manifest.json").unwrap().1).unwrap();
    assert_eq!(manifest["format"], "freehold-effect.template");
    assert!(entries.iter().any(|(k, _)| k == "project.free-effect"));
    for (k, v) in &entries {
        if !k.starts_with("media/") {
            assert_no_old_names(k, v);
        }
    }
    // The same template as EffectCraft wrote it: its format id and its project entry's name.
    let old_entries: Vec<(String, Vec<u8>)> = entries
        .iter()
        .map(|(k, v)| match k.as_str() {
            "manifest.json" => (k.clone(), String::from_utf8_lossy(v).replace("freehold-effect.template", "effectcraft-template").into_bytes()),
            "project.free-effect" => ("project.ecproj".to_string(), v.clone()),
            _ => (k.clone(), v.clone()),
        })
        .collect();
    let old = d.join("Card.ectemplate");
    std::fs::write(&old, effectcraft_lottie::zip::store(&old_entries)).unwrap();
    let mut o = Session::default();
    run(&mut o, "comp.new", json!({"name": "Main", "width": 64, "height": 64, "duration": 2}));
    run(&mut o, "essential.importTemplate", json!({"path": old.to_string_lossy()}));
    assert!(o.project.items.values().any(|i| i.name == "Card"), "the template EffectCraft wrote imports");
    // The Media Browser and the Open dialogs know the old extension as a template.
    assert!(names::is_template_name("Card.ectemplate") && names::template_open_extensions().contains(&"ectemplate"));
}

#[test]
fn an_animation_preset_effectcraft_wrote_applies() {
    let d = dir("preset");
    let mut s = Session::default();
    run(&mut s, "comp.new", json!({"name": "P", "width": 32, "height": 32, "duration": 2}));
    let layer = run(&mut s, "layer.newSolid", json!({"color": "#ff0000"}))["layer"].as_u64().unwrap();
    // Saved by Freehold: the new key and extension only.
    run(&mut s, "prop.set", json!({"layer": layer, "path": "transform/opacity", "value": 40}));
    run(&mut s, "prop.select", json!({"layer": layer, "path": "transform/opacity"}));
    let new = d.join("Half.free-effect-preset");
    run(&mut s, "anim.savePreset", json!({"path": new.to_string_lossy()}));
    let text = std::fs::read(&new).unwrap();
    assert!(String::from_utf8_lossy(&text).contains("freehold-effect.animationPreset"));
    assert_no_old_names("an animation preset", &text);
    // As EffectCraft wrote it.
    let old = d.join("Half.ecpreset");
    let preset = json!({"effectcraftAnimationPreset": 2, "name": "Half", "properties": [{"path": "transform/opacity", "value": {"t": "Scalar", "v": 50.0}, "keys": []}], "effects": []});
    std::fs::write(&old, serde_json::to_vec(&preset).unwrap()).unwrap();
    run(&mut s, "prop.set", json!({"layer": layer, "path": "transform/opacity", "value": 100}));
    run(&mut s, "anim.applyPreset", json!({"path": old.to_string_lossy(), "layers": [layer]}));
    let comp = s.project.comp(s.active_comp_id().unwrap()).unwrap();
    let l = comp.layer(effectcraft_engine::project::LayerId(layer)).unwrap();
    assert_eq!(l.props.prop("transform/opacity").unwrap().value.as_f64(), 50.0, "the preset EffectCraft wrote applied");
    // The Effects & Presets panel and the Apply dialog list the old extension as a preset.
    assert!(names::is_preset_name("Half.ecpreset") && names::preset_open_extensions().contains(&"ecpreset"));
}

#[test]
fn a_fresh_save_carries_only_freehold_names() {
    let d = dir("fresh");
    let mut s = Session::default();
    run(&mut s, "comp.new", json!({"name": "Fresh", "width": 32, "height": 32, "duration": 1}));
    let path = d.join("Fresh.free-effect");
    run(&mut s, "file.saveAs", json!({"path": path.to_string_lossy()}));
    assert_no_old_names("a new project", &std::fs::read(&path).unwrap());
    // Shortcuts and guides files carry Freehold's ids (EffectCraft's are only ever written by it).
    let guides = d.join("guides.json");
    run(&mut s, "view.addGuide", json!({"orientation": "vertical", "position": 10}));
    run(&mut s, "view.exportGuides", json!({"path": guides.to_string_lossy()}));
    let text = std::fs::read(&guides).unwrap();
    assert!(String::from_utf8_lossy(&text).contains("freehold-effect.guides"));
    assert_no_old_names("exported guides", &text);
}
