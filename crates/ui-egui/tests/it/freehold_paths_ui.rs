//! The ask for missing footage, through the real dialog code (written by brandkit): a person who
//! opens a project on another PC (the app started with it, as a double-click does) is asked once for
//! a folder by Relink Missing Footage, whose tree is searched for every missing file, and the answer
//! is cached, so the next open on that PC asks nothing; the author's PC never asks; the control
//! channel (an agent) is told what is missing, shown no dialog, and teaches the cache nothing.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use effectcraft_engine::Session;
use effectcraft_engine::freehold_paths as fp;
use effectcraft_engine::project::{Footage, FootageKind, ItemId, ItemKind};
use effectcraft_ui_egui::EffectcraftApp;
use effectcraft_ui_egui::control::ControlRequest;
use egui_kittest::Harness;
use serde_json::{Value, json};

/// The link cache is per process: these tests take turns.
static TURN: Mutex<()> = Mutex::new(());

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

/// A project in `<d>/Job` whose two clips sit in `<d>/Elsewhere/Shoot`, saved on the author's PC
/// (its cache `<d>/author.json`).
fn project(name: &str) -> (PathBuf, PathBuf, Vec<ItemId>) {
    let d = std::env::temp_dir().join(format!("freehold-effect-paths-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let shoot = d.join("Elsewhere").join("Shoot");
    std::fs::create_dir_all(&shoot).unwrap();
    std::fs::create_dir_all(d.join("Job")).unwrap();
    let mut s = session();
    let mut ids = vec![];
    for n in ["a.png", "b.png"] {
        let p = d.join("Elsewhere").join("Shoot").join(n);
        std::fs::write(&p, b"valid").unwrap();
        ids.push(Arc::make_mut(&mut s.project).add_item(n, Default::default(), None, ItemKind::Footage(still(&p.to_string_lossy()))));
    }
    let doc = d.join("Job").join("p.free-effect");
    fp::set_link_cache_file(Some(d.join("author.json")));
    s.execute("file.saveAs", json!({"path": doc.to_string_lossy()})).unwrap();
    (d, doc, ids)
}

/// The app as `main.rs` starts it with a project on its command line (a double-click), with a
/// folder dialog that answers `folder` and counts how often it was shown.
fn started_with(doc: &Path, folder: &Path) -> (Harness<'static, EffectcraftApp>, Rc<Cell<u32>>) {
    let mut s = session();
    s.check_footage_on_open = true;
    s.execute("file.open", json!({"path": doc.to_string_lossy()})).unwrap();
    let mut app = EffectcraftApp::new(s);
    let shown = Rc::new(Cell::new(0));
    let count = shown.clone();
    let answer = folder.to_string_lossy().into_owned();
    app.hooks.pick_folder = Some(Box::new(move || {
        count.set(count.get() + 1);
        Some(answer.clone())
    }));
    let h = Harness::builder().with_size(egui::vec2(1280.0, 800.0)).build_eframe(move |_| app);
    (h, shown)
}

fn missing(h: &Harness<'_, EffectcraftApp>, ids: &[ItemId]) -> usize {
    ids.iter().filter(|id| matches!(&h.state().session.project.item(**id).unwrap().kind, ItemKind::Footage(f) if f.missing)).count()
}

/// Runs frames until `done` or about ten seconds.
fn until(h: &mut Harness<'_, EffectcraftApp>, done: impl Fn(&Harness<'_, EffectcraftApp>) -> bool) {
    for _ in 0..200 {
        if done(h) {
            return;
        }
        h.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[test]
fn a_person_opening_on_another_pc_is_asked_once_and_the_answer_is_cached() {
    let _t = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (d, doc, ids) = project("ask");
    let shoot = d.join("Elsewhere");
    // the author's PC: started with the project, it asks nothing
    let (mut h, shown) = started_with(&doc, &shoot);
    h.run_steps(8);
    assert_eq!(shown.get(), 0, "the author's PC shows no dialog");
    assert_eq!(missing(&h, &ids), 0);
    drop(h);
    // another PC: asked once, and the folder's tree relinks both clips
    let other = d.join("other.json");
    fp::set_link_cache_file(Some(other.clone()));
    let (mut h, shown) = started_with(&doc, &shoot);
    until(&mut h, |h| missing(h, &ids) == 0);
    assert_eq!(shown.get(), 1, "asked exactly once");
    assert_eq!(missing(&h, &ids), 0, "the chosen folder's tree had both clips");
    let entries = std::fs::read_to_string(&other).unwrap();
    for n in ["a.png", "b.png"] {
        assert!(entries.contains(n), "the answer is cached: {entries}");
    }
    drop(h);
    // the next start with the project on that PC asks nothing
    let (mut h, shown) = started_with(&doc, &shoot);
    h.run_steps(8);
    assert_eq!(shown.get(), 0, "cached: no dialog");
    assert_eq!(missing(&h, &ids), 0);
    fp::set_link_cache_file(None);
}

fn send(h: &mut Harness<'_, EffectcraftApp>, tx: &std::sync::mpsc::Sender<ControlRequest>, method: &str, params: Value) -> Value {
    let (req, rx) = ControlRequest::new(method, params);
    tx.send(req).unwrap();
    for _ in 0..200 {
        h.run_steps(1);
        if let Ok(v) = rx.try_recv() {
            return v;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("no reply to {method}");
}

#[test]
fn the_control_channel_opens_silently_and_teaches_the_cache_nothing() {
    let _t = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (d, doc, ids) = project("control");
    let other = d.join("other.json");
    fp::set_link_cache_file(Some(other.clone()));
    let (tx, rx) = std::sync::mpsc::channel();
    let mut app = EffectcraftApp::new(session()).with_control(rx);
    let shown = Rc::new(Cell::new(0));
    let count = shown.clone();
    app.hooks.pick_folder = Some(Box::new(move || {
        count.set(count.get() + 1);
        None
    }));
    let mut h = Harness::builder().with_size(egui::vec2(1280.0, 800.0)).build_eframe(move |_| app);
    h.run_steps(2);
    let r = send(&mut h, &tx, "engine.execute", json!({"command": "file.open", "params": {"path": doc.to_string_lossy()}}));
    assert_eq!(r.to_string().matches("\"stored\"").count(), 2, "both clips reported missing: {r}");
    h.run_steps(8);
    assert_eq!(shown.get(), 0, "no dialog for an agent's open");
    let r = send(&mut h, &tx, "ui.menu.invoke", json!({"command": "file.relinkFootage"}));
    assert!(r.to_string().contains("folder"), "an agent passes the folder: {r}");
    assert_eq!(shown.get(), 0, "no folder dialog for an agent");
    let r = send(&mut h, &tx, "engine.execute", json!({"command": "file.relinkFootage", "params": {"folder": d.join("Elsewhere").to_string_lossy(), "wait": true}}));
    assert!(r.to_string().contains("\"relinked\":2"), "{r}");
    assert_eq!(missing(&h, &ids), 0);
    send(&mut h, &tx, "engine.execute", json!({"command": "file.save", "params": {}}));
    assert!(!other.exists(), "the agent's open, relink and save taught the cache nothing");
    fp::set_link_cache_file(None);
}
