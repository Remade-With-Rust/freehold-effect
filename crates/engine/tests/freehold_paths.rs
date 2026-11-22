//! No absolute paths in saved files, and the per-PC link cache (the user's rule, 2026-11-18; written
//! by brandkit): a file inside the project's folder is stored relative to it, anything else by file
//! name; the author's PC reopens silently through its private link cache; another PC is told what
//! is missing and a person is asked once; agents never ask and teach the cache nothing; old absolute
//! paths open from local drives only and are stripped on save; LUTs travel as text and nothing a
//! project names on another computer (`\\host\share`) is ever opened.
//!
//! The read-old proof runs these tests with `FH_PROOF_OFF=footage-path:absolute` (a debug build) and
//! expects `an_old_project_with_absolute_paths_opens_local_ones_only_and_the_next_save_strips_them`
//! to fail.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use effectcraft_engine::freehold_paths::{self as fp, ASK, stored};
use effectcraft_engine::project::{Footage, FootageKind, ItemId, ItemKind, Proxy};
use effectcraft_engine::{Event, Services, Session};
use serde_json::{Value, json};

/// The link cache and the agent flag are per process: these tests take turns.
static TURN: Mutex<()> = Mutex::new(());

fn turn() -> std::sync::MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("freehold-effect-paths-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn file(p: &Path) -> String {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"valid").unwrap();
    p.to_string_lossy().into_owned()
}

fn ps(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, p.clone()).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

/// Probes every existing file as a 64×48 PNG still (the metadata the clips were made with).
struct Probe;
impl effectcraft_engine::Importer for Probe {
    fn probe(&self, path: &str) -> Result<Footage, String> {
        if std::fs::read(path).map_err(|e| e.to_string())? != b"valid" {
            return Err("invalid media".into());
        }
        Ok(still(path))
    }
}

fn still(path: &str) -> Footage {
    Footage { path: path.into(), kind: FootageKind::Still, width: 64, height: 48, has_video: true, codec: "PNG".into(), ..Default::default() }
}

fn session() -> Session {
    Session { importer: Some(Arc::new(Probe)), ..Default::default() }
}

fn add(s: &mut Session, name: &str, f: Footage) -> ItemId {
    Arc::make_mut(&mut s.project).add_item(name, Default::default(), None, ItemKind::Footage(f))
}

fn footage(s: &Session, id: ItemId) -> &Footage {
    match &s.project.item(id).unwrap().kind {
        ItemKind::Footage(f) => f,
        _ => panic!("not footage"),
    }
}

fn asked(s: &mut Session) -> bool {
    s.drain_events().iter().any(|e| matches!(e, Event::Frontend { command, .. } if command == ASK))
}

/// File access that records every path it is asked about.
#[derive(Default)]
struct Recording(Mutex<Vec<String>>);
impl Recording {
    fn note(&self, p: &str) {
        self.0.lock().unwrap().push(p.to_string());
    }
    fn seen(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}
impl Services for Recording {
    fn read_file(&self, path: &str) -> std::io::Result<Vec<u8>> {
        self.note(path);
        std::fs::read(path)
    }
    fn write_file(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
        std::fs::write(path, data)
    }
    fn exists(&self, path: &str) -> bool {
        self.note(path);
        Path::new(path).exists()
    }
    fn stamp(&self, path: &str) -> Option<(u64, u128)> {
        self.note(path);
        let m = std::fs::metadata(path).ok()?;
        Some((m.len(), m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos()))
    }
}

/// No folder of this PC, user or machine name in `text`, in any spelling.
fn assert_no_host_folder(what: &str, text: &str, folders: &[&Path]) {
    let lower = text.to_lowercase();
    for f in folders {
        let f = f.to_string_lossy().to_lowercase();
        let unc = f.trim_start_matches(r"\\?\").to_string();
        for spelling in [unc.clone(), unc.replace('\\', "/"), unc.replace('\\', "\\\\")] {
            assert!(!lower.contains(&spelling), "{what} names {spelling}");
        }
    }
    let temp = std::env::temp_dir().to_string_lossy().to_lowercase();
    assert!(!lower.contains(temp.trim_end_matches('\\')) && !lower.contains(&temp.replace('\\', "\\\\").trim_end_matches('\\').to_string()), "{what} names the temp folder");
    // a drive path in any JSON string
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    fn walk(v: &Value, what: &str) {
        match v {
            Value::String(s) => {
                let b = s.as_bytes();
                assert!(!(b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')), "{what} holds the drive path {s}");
                assert!(!s.starts_with(r"\\"), "{what} holds the network path {s}");
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, what)),
            Value::Object(o) => o.values().for_each(|x| walk(x, what)),
            _ => {}
        }
    }
    walk(&v, what);
    // the user's and machine's names, as whole words (a three-letter name is inside "Timecode")
    for var in ["USERNAME", "COMPUTERNAME", "USER"] {
        if let Ok(name) = std::env::var(var) {
            let name = name.to_lowercase();
            if name.len() < 2 {
                continue;
            }
            let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_').collect();
            assert!(!words.contains(&name.as_str()), "{what} names {var} ({name})");
        }
    }
}

#[test]
fn the_rule() {
    let doc = if cfg!(windows) { r"C:\Jobs\Promo\promo.free-effect" } else { "/jobs/promo/promo.free-effect" };
    let at = |p: &str| if cfg!(windows) { format!(r"C:\Jobs\Promo\{}", p.replace('/', "\\")) } else { format!("/jobs/promo/{p}") };
    assert_eq!(stored(Some(doc), &at("Footage/a.mov")), "Footage/a.mov");
    assert_eq!(stored(Some(doc), &at("a.mov")), "a.mov");
    assert_eq!(stored(Some(doc), r"D:\Elsewhere\b.mov"), "b.mov");
    assert_eq!(stored(Some(doc), r"\\192.0.2.1\share\c.mov"), "c.mov");
    assert_eq!(stored(Some(doc), r"C:\Users\someone\Desktop\d.mov"), "d.mov");
    assert_eq!(stored(Some(doc), "/home/someone/e.mov"), "e.mov");
    assert_eq!(stored(Some(doc), "../f.mov"), "f.mov");
    assert_eq!(stored(Some(doc), "file://192.0.2.1/s/g.mov"), "g.mov");
    assert_eq!(stored(None, r"C:\Jobs\Promo\h.mov"), "h.mov");
    assert_eq!(stored(Some(doc), "Footage/i.mov"), "Footage/i.mov");
    assert_eq!(stored(Some(doc), "https://example.com/j.mov"), "https://example.com/j.mov");
    assert!(fp::network(r"\\host\share\x") && fp::network("//host/share/x") && fp::network(r"\\?\UNC\host\x") && fp::network(r"\\.\pipe\x") && !fp::network(r"C:\x") && !fp::network(r"\\?\C:\x"));
}

/// A project in `d/Job` with footage inside its folder, outside it (a still, a sequence and a proxy),
/// a Render Queue item rendering outside it and an overflow folder outside it.
struct Fixture {
    d: PathBuf,
    project: PathBuf,
    inside: (ItemId, String),
    outside: (ItemId, String),
    seq: (ItemId, Vec<String>),
    proxy: String,
    output: String,
    overflow: String,
}

fn fixture(name: &str) -> (Session, Fixture) {
    let d = dir(name);
    let job = d.join("Job");
    let elsewhere = d.join("Elsewhere");
    let inside = file(&job.join("Footage").join("inside.png"));
    let outside = file(&elsewhere.join("outside.png"));
    let seq: Vec<String> = (1..=3).map(|k| file(&elsewhere.join("Seq").join(format!("frame_{k:03}.png")))).collect();
    let proxy = file(&elsewhere.join("Proxies").join("outside proxy.png"));
    let mut s = session();
    let i = add(&mut s, "inside", still(&inside));
    let o = add(&mut s, "outside", still(&outside));
    let q = add(&mut s, "seq", Footage { kind: FootageKind::Sequence, sequence: seq.clone(), ..still(&seq[0]) });
    Arc::make_mut(&mut s.project).items.get_mut(&o).unwrap().proxy = Some(Box::new(Proxy { footage: still(&proxy), enabled: true }));
    run(&mut s, "comp.new", json!({"name": "Promo", "width": 64, "height": 48, "frameRate": 30, "duration": 1}));
    run(&mut s, "renderQueue.add", json!({}));
    let output = ps(&elsewhere.join("Renders").join("[compName].mp4"));
    let overflow = ps(&elsewhere.join("Overflow"));
    {
        let p = Arc::make_mut(&mut s.project);
        let it = p.render_queue.last_mut().unwrap();
        it.output.output = output.clone();
        it.last_output = Some(ps(&elsewhere.join("Renders").join("Promo.mp4")));
        p.render_prefs.overflow_folders = vec![overflow.clone()];
    }
    let project = job.join("promo.free-effect");
    (s, Fixture { d, project, inside: (i, inside), outside: (o, outside), seq: (q, seq), proxy, output, overflow })
}

fn saved(f: &Fixture) -> String {
    String::from_utf8(std::fs::read(&f.project).unwrap()).unwrap()
}

#[test]
fn the_authors_pc_reopens_silently_and_the_file_holds_no_absolute_path() {
    let _t = turn();
    let (mut s, f) = fixture("author");
    let cache = f.d.join("author-cache.json");
    fp::set_link_cache_file(Some(cache.clone()));
    run(&mut s, "file.saveAs", json!({"path": ps(&f.project)}));
    let text = saved(&f);
    assert_no_host_folder("the saved project", &text, &[&f.d]);
    for want in ["Footage/inside.png", "\"outside.png\"", "\"frame_001.png\"", "\"outside proxy.png\"", "\"[compName].mp4\""] {
        assert!(text.contains(want), "the file stores {want}");
    }
    assert!(!text.contains("Promo.mp4") && !text.contains("Overflow"), "no last render, no overflow folder outside the project");
    let entries = std::fs::read_to_string(&cache).unwrap();
    for p in [&f.outside.1, &f.seq.1[0], &f.proxy, &f.output, &f.overflow] {
        assert!(entries.contains(&p.replace('\\', "\\\\")), "the cache knows {p}");
    }
    assert!(!entries.contains("inside.png"), "a file inside the project needs no entry");

    let mut o = session();
    let r = run(&mut o, "file.open", json!({"path": ps(&f.project)}));
    assert_eq!(r["missingFiles"], json!([]), "{r}");
    assert!(!asked(&mut o), "the author's PC asks nothing");
    let same = |a: &str, b: &str| Path::new(a) == Path::new(b);
    assert!(same(&footage(&o, f.inside.0).path, &f.inside.1) && same(&footage(&o, f.outside.0).path, &f.outside.1), "absolute in memory");
    assert!(footage(&o, f.seq.0).sequence.iter().zip(&f.seq.1).all(|(a, b)| same(a, b)), "{:?}", footage(&o, f.seq.0).sequence);
    let px = &o.project.item(f.outside.0).unwrap().proxy.as_ref().unwrap().footage;
    assert!(same(&px.path, &f.proxy), "proxy {}", px.path);
    assert!(o.project.items.values().all(|i| !matches!(&i.kind, ItemKind::Footage(x) if x.missing)), "nothing missing");
    assert_eq!(o.project.render_queue[0].output.output, f.output, "this PC's output folder comes back");
    assert_eq!(o.project.render_prefs.overflow_folders, vec![f.overflow.clone()], "and its overflow folder");
    fp::set_link_cache_file(None);
}

#[test]
fn another_pc_reports_what_is_missing_and_one_folder_relinks_the_rest_and_is_cached() {
    let _t = turn();
    let (mut s, f) = fixture("another");
    fp::set_link_cache_file(Some(f.d.join("author-cache.json")));
    run(&mut s, "file.saveAs", json!({"path": ps(&f.project)}));
    // another PC: its own, empty cache
    let other = f.d.join("other-cache.json");
    fp::set_link_cache_file(Some(other.clone()));
    let mut o = session();
    let r = run(&mut o, "file.open", json!({"path": ps(&f.project)}));
    let missing: Vec<&str> = r["missingFiles"].as_array().unwrap().iter().filter_map(|m| m["stored"].as_str()).collect();
    assert_eq!(missing.len(), 2, "{r}");
    assert!(missing.contains(&"outside.png") && missing.contains(&"frame_001.png"), "{r}");
    assert!(footage(&o, f.outside.0).missing && footage(&o, f.seq.0).missing && !footage(&o, f.inside.0).missing);
    assert!(asked(&mut o), "a person's open asks (Relink Missing Footage)");
    assert!(!other.exists(), "an open teaches the cache nothing");
    // the person picks the folder the files are in: its tree is searched for every missing file
    let r = run(&mut o, "file.relinkFootage", json!({"folder": ps(&f.d.join("Elsewhere")), "wait": true}));
    assert_eq!(r["relinked"], 2, "{r}");
    let entries = std::fs::read_to_string(&other).unwrap();
    assert!(entries.contains(&f.outside.1.replace('\\', "\\\\")) && entries.contains(&f.seq.1[0].replace('\\', "\\\\")), "{entries}");
    run(&mut o, "file.save", json!({}));
    assert_no_host_folder("the project saved on another PC", &saved(&f), &[&f.d]);
    // the next open on that PC is silent
    let mut q = session();
    let r = run(&mut q, "file.open", json!({"path": ps(&f.project)}));
    assert_eq!(r["missingFiles"], json!([]), "{r}");
    assert!(!asked(&mut q));
    fp::set_link_cache_file(None);
}

#[test]
fn two_clips_with_one_name_from_two_folders_stay_apart() {
    let _t = turn();
    let d = dir("same-name");
    fp::set_link_cache_file(Some(d.join("cache.json")));
    let a = file(&d.join("A").join("clip.png"));
    let b = file(&d.join("B").join("clip.png"));
    let mut s = session();
    let (ia, ib) = (add(&mut s, "a", still(&a)), add(&mut s, "b", still(&b)));
    let project = d.join("Job").join("p.free-effect");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    run(&mut s, "file.saveAs", json!({"path": ps(&project)}));
    let mut o = session();
    run(&mut o, "file.open", json!({"path": ps(&project)}));
    assert_eq!((Path::new(&footage(&o, ia).path), Path::new(&footage(&o, ib).path)), (Path::new(&a), Path::new(&b)), "keyed by item");
    fp::set_link_cache_file(None);
}

#[test]
fn an_old_project_with_absolute_paths_opens_local_ones_only_and_the_next_save_strips_them() {
    let _t = turn();
    let d = dir("old");
    fp::set_link_cache_file(Some(d.join("cache.json")));
    let local = file(&d.join("Elsewhere").join("local.png"));
    let mut s = session();
    let l = add(&mut s, "local", still(&local));
    let n = add(&mut s, "share", still(r"\\192.0.2.1\share\far.png"));
    let u = add(&mut s, "url", still("file://192.0.2.1/s/url.png"));
    // the file as upstream (and Freehold -2) wrote it: absolute paths
    let project = d.join("Job").join("old.free-effect");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    std::fs::write(&project, s.project.to_file_json().unwrap()).unwrap();
    let rec = Arc::new(Recording::default());
    let mut o = Session { services: rec.clone(), importer: Some(Arc::new(Probe)), ..Default::default() };
    let r = run(&mut o, "file.open", json!({"path": ps(&project)}));
    assert!(Path::new(&footage(&o, l).path) == Path::new(&local) && !footage(&o, l).missing, "a local absolute path opens: {r}");
    assert!(footage(&o, n).missing && footage(&o, u).missing, "{r}");
    run(&mut o, "footage.check", json!({"wait": true}));
    for p in rec.seen() {
        assert!(!p.contains("192.0.2.1"), "asked about {p}");
    }
    assert!(!footage(&o, n).path.contains("192.0.2.1") && !footage(&o, u).path.contains("192.0.2.1"), "nothing on that host is held in memory");
    run(&mut o, "file.saveAs", json!({"path": ps(&project)}));
    let text = String::from_utf8(std::fs::read(&project).unwrap()).unwrap();
    assert_no_host_folder("the old project saved again", &text, &[&d]);
    for want in ["\"local.png\"", "\"far.png\"", "\"url.png\""] {
        assert!(text.contains(want), "{want}");
    }
    fp::set_link_cache_file(None);
}

#[test]
fn an_agent_is_told_what_is_missing_asks_nobody_and_teaches_the_cache_nothing() {
    let _t = turn();
    let (mut s, f) = fixture("agent");
    let cache = f.d.join("cache.json");
    fp::set_link_cache_file(Some(cache.clone()));
    run(&mut s, "file.saveAs", json!({"path": ps(&f.project)}));
    let other = f.d.join("other.json");
    fp::set_link_cache_file(Some(other.clone()));
    // the app's control channel: the open reports, asks nobody; its relink and save teach nothing
    fp::as_agent(|| {
        let mut o = session();
        let r = run(&mut o, "file.open", json!({"path": ps(&f.project)}));
        assert_eq!(r["missingFiles"].as_array().unwrap().len(), 2, "{r}");
        assert!(!asked(&mut o), "an agent's open asks nobody");
        let r = run(&mut o, "file.relinkFootage", json!({"folder": ps(&f.d.join("Elsewhere")), "wait": true}));
        assert_eq!(r["relinked"], 2, "{r}");
        run(&mut o, "file.save", json!({}));
    });
    assert!(!other.exists(), "the agent's relink and save left the cache alone");
    assert_no_host_folder("the agent's save", &saved(&f), &[&f.d]);
    // MCP: never reads the cache either, so even the author's PC only learns what is beside the project
    fp::set_link_cache_file(Some(cache.clone()));
    let before = std::fs::read(&cache).unwrap();
    fp::set_agent_process(true);
    let mut m = session();
    let r = m.execute("file.open", json!({"path": ps(&f.project)}));
    fp::set_agent_process(false);
    let r = r.unwrap();
    assert_eq!(r["missingFiles"].as_array().map(Vec::len), Some(2), "MCP doesn't read the cache: {r}");
    assert!(!asked(&mut m));
    assert_eq!(std::fs::read(&cache).unwrap(), before, "and doesn't write it");
    // a person's open of the same project still asks
    fp::set_link_cache_file(Some(other));
    let mut p = session();
    run(&mut p, "file.open", json!({"path": ps(&f.project)}));
    assert!(asked(&mut p));
    fp::set_link_cache_file(None);
}

fn identity_cube() -> String {
    let mut c = String::from("TITLE \"id\"\nLUT_3D_SIZE 2\n");
    for b in 0..2 {
        for g in 0..2 {
            for r in 0..2 {
                c += &format!("{r} {g} {b}\n");
            }
        }
    }
    c
}

/// A comp with one solid carrying Apply Color LUT, Color Grading (input LUT), OCIO File Transform,
/// OCIO Color Space Transform with a custom config, and Tracked Shape Matte, each naming `paths`.
fn effects_project(s: &mut Session, lut: &str, lumetri: &str, file: &str, config: &str, shapes: &str) -> u64 {
    run(s, "comp.new", json!({"name": "Grade", "width": 32, "height": 32, "frameRate": 30, "duration": 1}));
    let layer = run(s, "layer.newSolid", json!({"name": "Plate", "color": "#808080"}))["layer"].as_u64().unwrap();
    for (fx, sets) in [
        ("ec.utility.applylut", vec![("lut", json!(lut))]),
        ("ec.color.lumetri", vec![("basicCorrection/inputLut", json!(1)), ("basicCorrection/inputLutFile", json!(lumetri))]),
        ("ec.color.ociofile", vec![("file", json!(file))]),
        ("ec.color.ociocolorspace", vec![("config", json!(1)), ("configFile", json!(config))]),
        ("ec.obsolete.mochashape", vec![("shapeData", json!(shapes))]),
    ] {
        run(s, "effect.apply", json!({"layer": layer, "effect": fx}));
        let k = s.project.comp(s.active_comp_id().unwrap()).unwrap().layer(effectcraft_engine::project::LayerId(layer)).unwrap().props.sub("effects").unwrap().groups().count();
        for (param, v) in sets {
            run(s, "prop.set", json!({"layer": layer, "path": format!("effects/#{k}/{param}"), "value": v}));
        }
    }
    layer
}

#[test]
fn luts_travel_as_text_and_ocio_configs_by_the_rule() {
    let _t = turn();
    let d = dir("luts");
    fp::set_link_cache_file(Some(d.join("cache.json")));
    let looks = d.join("Looks");
    std::fs::create_dir_all(looks.join("ocio")).unwrap();
    let cube = ps(&looks.join("look.cube"));
    std::fs::write(&cube, identity_cube()).unwrap();
    let config = ps(&looks.join("ocio").join("config.ocio"));
    std::fs::write(&config, "ocio_profile_version: 2\nroles:\n  default: raw\ncolorspaces:\n  - !<ColorSpace>\n    name: raw\n").unwrap();
    let shapes = ps(&looks.join("shapes.json"));
    std::fs::write(&shapes, "[]").unwrap();
    let mut a = session();
    effects_project(&mut a, &cube, &cube, &cube, &config, &shapes);
    let project = d.join("Job").join("grade.free-effect");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    run(&mut a, "file.saveAs", json!({"path": ps(&project)}));
    let text = String::from_utf8(std::fs::read(&project).unwrap()).unwrap();
    assert_no_host_folder("a project with LUTs", &text, &[&d]);
    assert_eq!(text.matches("LUT_3D_SIZE 2").count(), 3, "the three .cube files travel as text");
    assert!(text.contains("\"config.ocio\""), "the OCIO config by name");
    // the author's PC finds the config again through its cache
    let mut o = session();
    let r = run(&mut o, "file.open", json!({"path": ps(&project)}));
    assert_eq!(r["missingFiles"], json!([]), "{r}");
    let json = o.project.to_file_json().unwrap();
    assert!(json.contains(&config.replace('\\', "\\\\")), "the config is held absolute in memory");
    fp::set_link_cache_file(None);
}

#[test]
fn a_received_project_naming_files_on_another_computer_never_contacts_it() {
    let _t = turn();
    use effectcraft_engine::effects::freehold_files as ff;
    let d = dir("smb");
    fp::set_link_cache_file(Some(d.join("cache.json")));
    let host = r"\\192.0.2.1\share";
    // what a received project could name: LUTs, an OCIO file and config, shape data, on that host
    let mut a = session();
    let layer = effects_project(&mut a, &format!(r"{host}\x.cube"), &format!(r"{host}\y.cube"), "//192.0.2.1/share/z.cube", &format!(r"{host}\config.ocio"), &format!(r"{host}\s.json"));
    let _ = layer;
    let project = d.join("received.free-effect");
    std::fs::write(&project, a.project.to_file_json().unwrap()).unwrap();
    let rec = Arc::new(Recording::default());
    let mut o = Session { services: rec.clone(), ..Default::default() };
    ff::take_seen();
    ff::record(true);
    let r = run(&mut o, "file.open", json!({"path": ps(&project)}));
    assert_eq!(r["missingFiles"].as_array().unwrap().len(), 5, "{r}");
    // render a frame through every effect
    let png = d.join("frame.png");
    run(&mut o, "comp.saveFrameAs", json!({"path": ps(&png)}));
    assert!(png.is_file());
    let seen: Vec<String> = ff::take_seen().into_iter().chain(rec.seen()).collect();
    for p in &seen {
        assert!(!p.contains("192.0.2.1"), "asked about {p}");
    }
    let held = o.project.to_file_json().unwrap();
    assert!(!held.contains("192.0.2.1"), "nothing on that host is held in memory");
    // the effects' own guard, whoever set the path: a network path is never opened or looked for
    assert!(effectcraft_engine::effects::load_lut(&format!(r"{host}\direct.cube")).is_none());
    assert!(effectcraft_engine::effects::ocio_config::load_config(&format!(r"{host}\direct.ocio")).is_err());
    let cfg = "ocio_profile_version: 2\nsearch_path: \\\\192.0.2.1\\share\\luts\nroles:\n  default: a\ncolorspaces:\n  - !<ColorSpace>\n    name: a\n    from_scene_reference: !<FileTransform> {src: far.cube}\n";
    let _ = effectcraft_engine::effects::ocio_config::load_config(cfg);
    let seen = ff::take_seen();
    assert!(seen.iter().all(|p| !p.contains("192.0.2.1")), "{seen:?}");
    // and the recorder sees what an effect does read: a local LUT path renders and is recorded
    let cube = d.join("local.cube");
    std::fs::write(&cube, identity_cube()).unwrap();
    assert!(effectcraft_engine::effects::load_lut(&ps(&cube)).is_some());
    let seen = ff::take_seen();
    ff::record(false);
    assert!(seen.iter().any(|p| Path::new(p) == cube), "the recorder records reads: {seen:?}");
    assert!(!ff::local(Path::new(r"\\192.0.2.1\share\x.cube")) && !ff::local(Path::new("//192.0.2.1/share/x")));
    fp::set_link_cache_file(None);
}

#[test]
fn collected_projects_templates_copies_and_auto_saves_store_no_host_folder() {
    let _t = turn();
    let (mut s, f) = fixture("collect");
    fp::set_link_cache_file(Some(f.d.join("cache.json")));
    run(&mut s, "file.saveAs", json!({"path": ps(&f.project)}));
    // Collect Files: footage and proxies copied, the collected project relative to itself
    let out = f.d.join("Collected");
    let r = run(&mut s, "file.collectFiles", json!({"folder": ps(&out)}));
    let collected = std::fs::read_to_string(r["project"].as_str().unwrap()).unwrap();
    assert_no_host_folder("the collected project", &collected, &[&f.d]);
    assert!(collected.contains("(Footage)/outside.png") && collected.contains("(Footage)/(Proxies)/outside proxy.png"), "{collected}");
    assert!(out.join("(Footage)").join("(Proxies)").join("outside proxy.png").is_file(), "the proxy is collected");
    // Save a Copy and the XML copy
    let copy = f.d.join("Job").join("copy.free-effect");
    run(&mut s, "file.saveCopy", json!({"path": ps(&copy)}));
    assert_no_host_folder("Save a Copy", &std::fs::read_to_string(&copy).unwrap(), &[&f.d]);
    let xml = f.d.join("Job").join("copy.free-effect-xml");
    run(&mut s, "file.saveCopyAsXml", json!({"path": ps(&xml)}));
    let x = std::fs::read_to_string(&xml).unwrap();
    assert!(!x.to_lowercase().contains(&f.d.to_string_lossy().to_lowercase()) && x.contains("outside.png"), "the XML copy");
    // an auto-save beside the project: relative to the copy itself
    let path = s.autosave_now().unwrap();
    s.autosave_wait().unwrap();
    assert_no_host_folder("an auto-save copy", &std::fs::read_to_string(&path).unwrap(), &[&f.d]);
    // one in the app's own folder (untitled projects, MCP) keeps its paths: it never travels
    let app_dir = f.d.join("AppData");
    let kept = fp::autosave_json(&s.project, &app_dir.join("x.free-effect"), Some(&app_dir));
    assert!(kept.contains(&f.outside.1.replace('\\', "\\\\")));
    fp::set_link_cache_file(None);
}

#[test]
fn an_essential_graphics_template_names_unreadable_footage_and_the_import_finds_it_beside() {
    let _t = turn();
    let d = dir("template");
    fp::set_link_cache_file(Some(d.join("cache.json")));
    let mut s = session();
    let gone = d.join("Elsewhere").join("gone.png");
    let id = add(&mut s, "gone", still(&ps(&gone)));
    run(&mut s, "comp.new", json!({"name": "Card", "width": 32, "height": 32, "frameRate": 30, "duration": 1}));
    run(&mut s, "layer.addItem", json!({"item": id.0}));
    let solid = run(&mut s, "layer.newSolid", json!({"name": "BG", "color": "#ffffff"}))["layer"].as_u64().unwrap();
    run(&mut s, "essential.addProperty", json!({"layer": solid, "path": "transform/opacity"}));
    let t = d.join("Card.free-effect-templatez");
    run(&mut s, "essential.exportTemplate", json!({"path": ps(&t)}));
    let bytes = std::fs::read(&t).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(!text.to_lowercase().contains(&d.to_string_lossy().to_lowercase()), "the template names no host folder");
    assert!(text.contains("\"gone.png\""), "the file it couldn't carry by name");
    // another PC has the file beside the template
    let there = file(&d.join("gone.png"));
    let mut o = session();
    run(&mut o, "essential.importTemplate", json!({"path": ps(&t)}));
    let found = o.project.items.values().any(|i| matches!(&i.kind, ItemKind::Footage(x) if Path::new(&x.path) == Path::new(&there) && !x.missing));
    assert!(found, "found beside the template");
    fp::set_link_cache_file(None);
}

#[test]
fn an_animation_preset_carries_its_lut_as_text() {
    let _t = turn();
    let d = dir("preset");
    std::fs::create_dir_all(d.join("Looks")).unwrap();
    let cube = d.join("Looks").join("look.cube");
    std::fs::write(&cube, identity_cube()).unwrap();
    let mut a = session();
    run(&mut a, "comp.new", json!({"name": "P", "width": 32, "height": 32, "frameRate": 30, "duration": 1}));
    let layer = run(&mut a, "layer.newSolid", json!({"name": "Plate", "color": "#808080"}))["layer"].as_u64().unwrap();
    run(&mut a, "effect.apply", json!({"layer": layer, "effect": "ec.utility.applylut"}));
    run(&mut a, "prop.set", json!({"layer": layer, "path": "effects/#1/lut", "value": ps(&cube)}));
    run(&mut a, "effect.apply", json!({"layer": layer, "effect": "ec.utility.applylut"}));
    run(&mut a, "prop.set", json!({"layer": layer, "path": "effects/#2/lut", "value": ps(&cube)}));
    let preset = d.join("Look.free-effect-preset");
    let r = run(&mut a, "anim.savePreset", json!({"path": ps(&preset)}));
    assert!(r["effects"].as_u64().unwrap_or(0) >= 1, "{r}");
    let text = std::fs::read_to_string(&preset).unwrap();
    assert!(text.contains("LUT_3D_SIZE 2"), "the LUT travels as text");
    assert!(!text.to_lowercase().contains(&d.to_string_lossy().to_lowercase().replace('\\', "\\\\")), "no host folder");
}

// ---- Effect -4: NT paths (`\??\`) and the other spellings of another computer (the release audit's X9)
//
// -3's `freehold_files::local` asked std where a path leads: `std::path::absolute` makes
// `C:\??\UNC\host\share\x.cube` of `\??\UNC\host\share\x.cube` (std sees no prefix), a drive path, so
// the path counted as this computer's; the open then handed the raw text to Windows, which passes
// `\??\` to the kernel unchanged, and `\??\UNC\host\share` reached the SMB server. Each test below
// checks `local()` for its paths before anything reads one, so on -3's code it fails before any file
// call.

/// The spellings of another computer and of devices that must never be opened.
const FAR: &[&str] = &[
    r"\??\UNC\192.0.2.1\share\x.cube",
    "/??/UNC/192.0.2.1/share/x.cube",
    r"\??/UNC/192.0.2.1/share/x.cube",
    r"\??\GLOBALROOT\Device\Mup\192.0.2.1\share\x.cube",
    r"\\?\UNC\192.0.2.1\share\x.cube",
    "//?/UNC/192.0.2.1/share/x.cube",
    r"\\?\GLOBALROOT\Device\Mup\192.0.2.1\share\x.cube",
    r"\\.\UNC\192.0.2.1\share\x.cube",
    "//./UNC/192.0.2.1/share/x.cube",
    r"\\.\pipe\192.0.2.1",
    r"\\192.0.2.1\share\x.cube",
    "//192.0.2.1/share/x.cube",
    r"\/192.0.2.1/share/x.cube",
    r"\\192.0.2.1\share\..\x.cube",
    "  \\??\\UNC\\192.0.2.1\\share\\x.cube",
    "\t//192.0.2.1/share/x.cube",
];

/// Nothing the recorder saw is one of `far` or names that host or an NT path.
fn assert_never_opened(seen: &[String], far: &[&str]) {
    for s in seen {
        assert!(!far.iter().any(|f| f.trim() == s.trim()) && !s.contains("192.0.2.1") && !s.contains("??"), "opened or looked for {s}");
    }
}

#[cfg(windows)]
#[test]
fn an_nt_unc_path_is_never_opened_by_an_effect() {
    let _t = turn();
    use effectcraft_engine::effects::freehold_files as ff;
    let far = r"\??\UNC\192.0.2.1\share\x.cube";
    assert!(!ff::local(Path::new(far)), "local() took {far} for this computer's");
    assert!(ff::remote(far));
    ff::take_seen();
    ff::record(true);
    assert!(ff::read_text(far).is_none());
    assert_eq!(ff::read_text_io(Path::new(far)).unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
    assert!(!ff::exists(Path::new(far)));
    assert!(effectcraft_engine::effects::load_lut(far).is_none());
    assert!(effectcraft_engine::effects::ocio_config::load_config(r"\??\UNC\192.0.2.1\share\config.ocio").is_err());
    let cfg = "ocio_profile_version: 2\nsearch_path: \\??\\UNC\\192.0.2.1\\share\\luts\nroles:\n  default: a\ncolorspaces:\n  - !<ColorSpace>\n    name: a\n    from_scene_reference: !<FileTransform> {src: far.cube}\n";
    let _ = effectcraft_engine::effects::ocio_config::load_config(cfg);
    let seen = ff::take_seen();
    ff::record(false);
    assert_never_opened(&seen, &[far]);
}

#[cfg(windows)]
#[test]
fn every_nt_path_is_refused_even_one_naming_a_drive() {
    // `\??\C:\…` is this computer's file, but the simplest safe rule refuses every NT path: a project
    // has no reason to hold one, and `\??\` names the kernel's object namespace, not a file
    let _t = turn();
    use effectcraft_engine::effects::freehold_files as ff;
    let d = dir("nt-drive");
    let cube = d.join("look.cube");
    std::fs::write(&cube, identity_cube()).unwrap();
    let nt = format!(r"\??\{}", ps(&cube));
    let nt_slash = nt.replace('\\', "/");
    let globalroot = r"\??\GLOBALROOT\Device\Mup\192.0.2.1\share\x.cube";
    for p in [nt.as_str(), nt_slash.as_str(), globalroot] {
        assert!(!ff::local(Path::new(p)), "local() took {p} for this computer's");
    }
    ff::take_seen();
    ff::record(true);
    for p in [nt.as_str(), nt_slash.as_str(), globalroot] {
        assert!(ff::read_text(p).is_none() && !ff::exists(Path::new(p)) && effectcraft_engine::effects::load_lut(p).is_none(), "{p}");
        assert!(ff::read(Path::new(p)).is_err() && ff::metadata(Path::new(p)).is_err(), "{p}");
    }
    // the same file by its drive path reads, and the recorder sees it (so the check above counts)
    assert!(effectcraft_engine::effects::load_lut(&ps(&cube)).is_some());
    let seen = ff::take_seen();
    ff::record(false);
    assert_never_opened(&seen.iter().filter(|s| Path::new(s.as_str()) != cube).cloned().collect::<Vec<_>>(), &[nt.as_str(), nt_slash.as_str(), globalroot]);
    assert!(seen.iter().any(|s| Path::new(s.as_str()) == cube), "{seen:?}");
}

#[cfg(windows)]
#[test]
fn verbatim_unc_device_and_forward_slash_spellings_are_never_opened() {
    let _t = turn();
    use effectcraft_engine::effects::freehold_files as ff;
    for p in FAR {
        assert!(!ff::local(Path::new(p)), "local() took {p:?} for this computer's");
    }
    let d = dir("spellings");
    let cube = d.join("look.cube");
    std::fs::write(&cube, identity_cube()).unwrap();
    let verbatim = format!(r"\\?\{}", ps(&cube));
    ff::take_seen();
    ff::record(true);
    for p in FAR {
        assert!(ff::read_text(p).is_none(), "{p:?}");
        assert!(ff::read_text_io(Path::new(p)).is_err() && !ff::exists(Path::new(p)), "{p:?}");
        assert!(ff::read(Path::new(p)).is_err() && ff::metadata(Path::new(p)).is_err(), "{p:?}");
        assert!(effectcraft_engine::effects::load_lut(p).is_none(), "{p:?}");
    }
    // a verbatim drive path (`\\?\C:\…`) is this computer's: it reads, and is recorded
    assert!(ff::local(Path::new(&verbatim)) && effectcraft_engine::effects::load_lut(&verbatim).is_some(), "{verbatim}");
    let seen = ff::take_seen();
    ff::record(false);
    assert_never_opened(&seen.iter().filter(|s| s.as_str() != verbatim).cloned().collect::<Vec<_>>(), FAR);
    assert!(seen.contains(&verbatim), "{seen:?}");
}

#[test]
fn saved_path_handling_calls_every_spelling_another_computer() {
    // freehold_paths::network (old absolute paths, the link cache, outputs and overflow folders) reads
    // the text on every OS, as the effects do
    for p in FAR.iter().copied().chain([
        r"\??\C:\x.cube",
        r"\??",
        "file://192.0.2.1/share/x.cube",
        "file:////192.0.2.1/share/x.cube",
        "file:///%5C%5C192.0.2.1%5Cshare%5Cx.cube",
        r"\\?\C:",
        "//?/C:/x.cube",
        "NUL",
    ]) {
        assert!(fp::network(p), "network({p:?})");
    }
    for p in [r"C:\x.cube", "C:/x.cube", r"\\?\C:\x.cube", "Looks/x.cube", "x.cube", r"\Looks\x.cube", "/home/someone/x.cube", "file:///C:/x.cube", "https://example.com/x.cube"] {
        assert!(!fp::network(p), "network({p:?})");
    }
}

#[test]
fn an_old_project_naming_nt_paths_opens_them_missing_and_holds_nothing_on_that_host() {
    let _t = turn();
    use effectcraft_engine::effects::freehold_files as ff;
    let d = dir("old-nt");
    fp::set_link_cache_file(Some(d.join("cache.json")));
    let mut s = session();
    let n = add(&mut s, "nt", still(r"\??\UNC\192.0.2.1\share\far.png"));
    let f = add(&mut s, "slash", still("/??/UNC/192.0.2.1/share/fwd.png"));
    effects_project(&mut s, r"\??\UNC\192.0.2.1\share\x.cube", "/??/UNC/192.0.2.1/share/y.cube", r"\\?\UNC\192.0.2.1\share\z.cube", r"\??\UNC\192.0.2.1\share\config.ocio", r"\??\UNC\192.0.2.1\share\s.json");
    // the file as upstream wrote it (the paths as they were set)
    let project = d.join("Job").join("old.free-effect");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    std::fs::write(&project, s.project.to_file_json().unwrap()).unwrap();
    let rec = Arc::new(Recording::default());
    let mut o = Session { services: rec.clone(), importer: Some(Arc::new(Probe)), ..Default::default() };
    ff::take_seen();
    ff::record(true);
    let r = run(&mut o, "file.open", json!({"path": ps(&project)}));
    assert!(footage(&o, n).missing && footage(&o, f).missing, "{r}");
    let held = o.project.to_file_json().unwrap();
    assert!(!held.contains("192.0.2.1"), "nothing on that host is held in memory: {held}");
    run(&mut o, "footage.check", json!({"wait": true}));
    let png = d.join("frame.png");
    run(&mut o, "comp.saveFrameAs", json!({"path": ps(&png)}));
    let seen: Vec<String> = ff::take_seen().into_iter().chain(rec.seen()).collect();
    ff::record(false);
    for p in &seen {
        assert!(!p.contains("192.0.2.1") && !p.contains("??"), "asked about {p}");
    }
    run(&mut o, "file.saveAs", json!({"path": ps(&project)}));
    let text = String::from_utf8(std::fs::read(&project).unwrap()).unwrap();
    assert!(!text.contains("192.0.2.1") && text.contains("\"far.png\"") && text.contains("\"fwd.png\""), "{text}");
    fp::set_link_cache_file(None);
}
