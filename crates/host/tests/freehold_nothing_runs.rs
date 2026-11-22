//! FH-21 (Tim, 2026-11-14), written by brandkit: in Freehold Effect nothing runs on its own until a
//! person turns it on. Counts what runs, off and then on, for each switch:
//! - expressions: a project's expression is not evaluated (the property keeps its keyframed value),
//!   and turned on, the same expression runs;
//! - plug-ins: a WebAssembly effect plug-in is not loaded, and turned on, it loads; an external effect
//!   helper (a program) is not started, and turned on, starting it is attempted;
//! - startup scripts: a script in `Scripts/Startup` does not run (and the project is unchanged), and
//!   turned on, it runs.
//!
//! A test binary of its own, and one test: the switches are process-wide.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use effectcraft_engine::Session;
use effectcraft_engine::project::freehold::run::{self, Switch};
use serde_json::{Value, json};

fn exec(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, p.clone()).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

/// The layer's opacity as the renderer evaluates it now.
fn opacity(s: &Session, layer: u64) -> f64 {
    let cid = s.active_comp_id().unwrap();
    let comp = s.project.comp(cid).unwrap();
    let mut ctx = effectcraft_engine::render::EvalCtx::new(&s.project, cid, comp, s.time());
    ctx.expr = s.expr.as_deref();
    let l = comp.layer(effectcraft_engine::project::LayerId(layer)).unwrap();
    ctx.value(l, l.props.prop("transform/opacity").unwrap()).as_f64()
}

/// A WebAssembly plug-in in the text format (as upstream's host tests write one).
fn wat_plugin(id: &str) -> String {
    let manifest = format!(r#"{{"api":1,"id":"{id}","name":"Freehold {id}","category":"Test Plug-ins","version":"1","params":[]}}"#);
    let len = manifest.len();
    let escaped = manifest.replace('"', "\\\"");
    format!(
        r#"(module
  (memory (export "memory") 2)
  (data (i32.const 16) "{escaped}")
  (func (export "ec_api_version") (result i32) i32.const 1)
  (func (export "ec_manifest_ptr") (result i32) i32.const 16)
  (func (export "ec_manifest_len") (result i32) i32.const {len})
  (func (export "ec_alloc") (param i32) (result i32) i32.const 1024)
  (func (export "ec_render") (param i32 i32 i32 i32 i32 f64 f64) (result i32) i32.const 0))"#
    )
}

#[test]
fn nothing_runs_until_a_person_turns_it_on() {
    let dir = std::env::temp_dir().join(format!("freehold-effect-nothing-runs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // --- Expressions. A project with an expression on a layer's opacity (100 keyframed, 50 by the
    // expression), saved and opened again as a person would.
    let mut s = effectcraft_host::session();
    exec(&mut s, "comp.new", json!({"name": "E", "width": 32, "height": 32, "duration": 2}));
    let layer = exec(&mut s, "layer.newSolid", json!({"color": "#ffffff"}))["layer"].as_u64().unwrap();
    exec(&mut s, "prop.set", json!({"layer": layer, "path": "transform/opacity", "value": 100}));
    exec(&mut s, "prop.setExpression", json!({"layer": layer, "path": "transform/opacity", "expression": "50"}));
    let project = dir.join("expression.free-effect");
    exec(&mut s, "file.saveAs", json!({"path": project.to_string_lossy()}));

    run::start_with_everything_off();
    let mut s = effectcraft_host::session();
    exec(&mut s, "file.open", json!({"path": project.to_string_lossy()}));
    let before = run::times_ran(Switch::Expressions);
    assert_eq!(opacity(&s, layer), 100.0, "off: the property keeps its keyframed value");
    let _ = s.render(s.active_comp_id().unwrap(), effectcraft_engine::time::Tick::ZERO, Default::default());
    assert_eq!(run::times_ran(Switch::Expressions), before, "off: no expression ran, in an evaluation or a render");

    run::turn_on_for_this_run(Switch::Expressions);
    assert_eq!(opacity(&s, layer), 50.0, "on: the same expression runs");
    assert!(run::times_ran(Switch::Expressions) > before, "on: the run is counted");

    // --- WebAssembly plug-ins.
    run::start_with_everything_off();
    let plugin = dir.join("freehold-off.wasm");
    std::fs::write(&plugin, wat_plugin("org.freehold.test.off")).unwrap();
    let mut s = effectcraft_host::session();
    let before = run::times_ran(Switch::Plugins);
    let err = s.execute("effect.plugins.load", json!({"path": plugin.to_string_lossy()})).unwrap_err().to_string();
    assert!(err.contains("off"), "off: the person is told why ({err})");
    assert_eq!(run::times_ran(Switch::Plugins), before, "off: no plug-in module loaded");
    assert!(!exec(&mut s, "effect.plugins.list", json!({}))["plugins"].as_array().unwrap().iter().any(|p| p["id"] == "org.freehold.test.off"));

    run::turn_on_for_this_run(Switch::Plugins);
    exec(&mut s, "effect.plugins.load", json!({"path": plugin.to_string_lossy()}));
    assert_eq!(run::times_ran(Switch::Plugins), before + 1, "on: the plug-in loaded");
    assert!(exec(&mut s, "effect.plugins.list", json!({}))["plugins"].as_array().unwrap().iter().any(|p| p["id"] == "org.freehold.test.off"));

    // --- External effect helpers: a file named like a helper (not a real program).
    run::start_with_everything_off();
    let helpers = dir.join("helpers");
    std::fs::create_dir_all(&helpers).unwrap();
    let fake = helpers.join(if cfg!(windows) { "effectcraft-helper-freehold.exe" } else { "effectcraft-helper-freehold" });
    std::fs::write(&fake, b"not a program").unwrap();
    let before = run::times_ran(Switch::Plugins);
    let r = effectcraft_helper_host::scan_paths(std::slice::from_ref(&helpers), true);
    assert_eq!(run::times_ran(Switch::Plugins), before, "off: no helper program started ({r})");
    assert!(r["errors"].to_string().contains("off"), "off: the scan says why ({r})");
    run::turn_on_for_this_run(Switch::Plugins);
    let r = effectcraft_helper_host::scan_paths(std::slice::from_ref(&helpers), true);
    assert!(run::times_ran(Switch::Plugins) > before, "on: starting the helper was attempted ({r})");
    effectcraft_helper_host::stop_all();

    // --- Startup scripts: one that adds a composition.
    run::start_with_everything_off();
    let config = dir.join("config");
    std::fs::create_dir_all(config.join("Scripts").join("Startup")).unwrap();
    std::fs::write(config.join("Scripts").join("Startup").join("add comp.jsx"), "app.project.items.addComp(\"From Startup\", 64, 64, 1, 1, 30);").unwrap();
    let mut s = effectcraft_host::session();
    s.config = Some(Arc::new(effectcraft_engine::config::DirConfig::new(&config)));
    let before = run::times_ran(Switch::Scripts);
    let r = exec(&mut s, "file.runStartupScripts", json!({}));
    assert!(r["off"].is_string(), "off: the result says why ({r})");
    assert_eq!(run::times_ran(Switch::Scripts), before, "off: no startup script ran");
    assert!(!s.project.items.values().any(|i| i.name == "From Startup"), "off: the project is unchanged");
    run::turn_on_for_this_run(Switch::Scripts);
    let r = exec(&mut s, "file.runStartupScripts", json!({}));
    assert_eq!(run::times_ran(Switch::Scripts), before + 1, "on: the startup script ran ({r})");
    assert!(s.project.items.values().any(|i| i.name == "From Startup"), "on: it changed the project ({r})");

    let _ = std::fs::remove_dir_all(&dir);
}
