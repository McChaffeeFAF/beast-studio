//! M3b/T4: skins through MCP alone (M3b criterion 5, "every skin control readable and
//! drivable by agents"). An agent imports the generated DecentSampler skin fixture (linked:
//! the samples stay in the library, the images are copied into the project), reads where
//! each control sits on the skin, sees the panel with `snapshot { kind: skin }`, moves a
//! control and sees the frame change, then writes a skin of its own with `sampler.skin_set`
//! from built-in images.

use super::*;
use crate::agent::Block;
use ph_analysis::skin::decode_png;
use ph_commands::{Grant, Scope};
use serde_json::{Value, json};
use std::path::Path;

fn studio(dir: &Path) -> Studio {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    Studio::start(
        StudioConfig {
            project_dir: dir.to_path_buf(),
            assets_dir: assets,
            library_roots: vec![],
            exports_dir: None,
            projects_dir: None,
            engine: EngineConfig::default(),
            audio: AudioMode::Silent,
            plugins: Default::default(),
        },
        Project::empty("skins"),
    )
    .unwrap()
}

/// The project once `ready` holds. The snapshot is published on the bridge thread a moment
/// after a command commits, so reading it straight after a command can race (seen on CI).
fn project_when(
    s: &Studio,
    what: &str,
    ready: impl Fn(&ph_core::Project) -> bool,
) -> std::sync::Arc<ph_core::Project> {
    let t = std::time::Instant::now();
    loop {
        let p = s.handle().project();
        if ready(&p) {
            return p;
        }
        assert!(
            t.elapsed() < std::time::Duration::from_secs(20),
            "timed out: {what}"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn call(a: &Agent, tool: &str, args: Value) -> crate::agent::ToolOutput {
    let out = a.call("claude", tool, args.clone());
    assert!(!out.is_error, "{tool} {args}: {:?}", out.blocks);
    out
}

fn value(a: &Agent, tool: &str, args: Value) -> Value {
    call(a, tool, args).value().unwrap_or(Value::Null)
}

fn image(out: &crate::agent::ToolOutput) -> ph_analysis::skin::Image {
    let png = out
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Image(p) => Some(p.clone()),
            _ => None,
        })
        .expect("an image");
    decode_png(&png).unwrap()
}

fn control<'a>(view: &'a Value, name: &str) -> &'a Value {
    view["instruments"][0]["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("control {name} in {view}"))
}

#[test]
fn an_agent_reads_sees_and_drives_an_imported_skin() {
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path());
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    let lib = dir.path().join("library");
    let preset = ph_sampler_formats::build::skins::write_ds_skin(&lib).unwrap();
    let run = |id: &str, params: Value| value(&a, "run", json!({ "id": id, "params": params }));
    let out = run(
        "sampler.import",
        json!({ "path": preset.to_string_lossy() }),
    );
    let r = &out["results"][0]["result"];
    assert_eq!(r["collected"], false, "the samples stay linked: {out}");

    // the images were copied into the project, which the instrument's ui_folder names
    let p = project_when(&s, "the imported instrument", |p| {
        p.instruments.contains_key(&ph_core::InstrumentId(0))
    });
    let inst = &p.instruments[&ph_core::InstrumentId(0)];
    let ui_folder = inst.ui_folder.clone().expect("ui_folder");
    assert!(ui_folder.starts_with("instruments/"), "{ui_folder}");
    assert!(
        dir.path()
            .join(&ui_folder)
            .join("ui/images/knob.png")
            .is_file()
    );

    // every skin widget's control is readable: where it sits, and its value
    let v = value(&a, "get_state", json!({ "view": "controls" }));
    let vol = control(&v, "Volume");
    assert_eq!(vol["skin"][0]["kind"], "knob", "{v}");
    assert_eq!(
        vol["skin"][0]["rect"],
        json!([20.0, 20.0, 90.0, 92.0]),
        "{v}"
    );
    for c in v["instruments"][0]["controls"].as_array().unwrap() {
        assert!(
            c["skin"].is_array(),
            "every control of this panel is on the skin: {c}"
        );
    }
    let sk = &v["instruments"][0]["skin"];
    assert_eq!(sk["widgets"], 7, "{sk}");
    assert_eq!(sk["warnings"], json!([]), "{sk}");

    // see it, in two themes: the chrome differs, the panel does not
    let red = image(&call(
        &a,
        "snapshot",
        json!({ "kind": "skin", "theme": "red-line", "width": 482 }),
    ));
    let slate = image(&call(
        &a,
        "snapshot",
        json!({ "kind": "skin", "theme": "neon-slate", "width": 482 }),
    ));
    assert_eq!((red.width, red.height), (482, 326));
    if std::env::var_os("PH_SCREENSHOTS").is_some_and(|v| v == "1") {
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/reports/m3b-skins");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("agent-ds-red-line.png"), red.png()).unwrap();
        std::fs::write(out.join("agent-ds-neon-slate.png"), slate.png()).unwrap();
    }
    let px = |i: &ph_analysis::skin::Image, x: u32, y: u32| {
        let k = ((y * i.width + x) * 4) as usize;
        i.rgba[k..k + 4].to_vec()
    };
    assert_ne!(
        px(&red, 2, 2),
        px(&slate, 2, 2),
        "the title bar follows the theme"
    );
    let panel = |i: &ph_analysis::skin::Image| -> Vec<u8> {
        (30..i.height - 2)
            .flat_map(|y| (2..i.width - 2).flat_map(move |x| px(i, x, y)))
            .collect()
    };
    assert!(panel(&red) == panel(&slate), "the skin ignores the theme");

    // drive it: the knob's frame follows the control
    let vid = vol["id"].as_u64().unwrap();
    run(
        "sampler.control_set",
        json!({ "instrument": 0, "control": vid, "value": 0.0 }),
    );
    let low = image(&call(
        &a,
        "snapshot",
        json!({ "kind": "skin", "theme": "red-line", "width": 482 }),
    ));
    let knob = |i: &ph_analysis::skin::Image| -> Vec<u8> {
        (50..120)
            .flat_map(|y| (25..110).flat_map(move |x| px(i, x, y)))
            .collect()
    };
    assert!(knob(&low) != knob(&red), "the knob shows another frame");

    // an unknown theme or an instrument without a skin is a plain error
    let bad = a.call(
        "claude",
        "snapshot",
        json!({ "kind": "skin", "theme": "pink" }),
    );
    assert!(bad.is_error);
}

#[test]
fn an_agent_writes_a_skin_from_built_in_images() {
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path());
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    let run = |id: &str, params: Value| value(&a, "run", json!({ "id": id, "params": params }));
    run("sampler.new", json!({ "name": "Pad", "group": "Main" }));
    let none = a.call(
        "claude",
        "snapshot",
        json!({ "kind": "skin", "instrument": 0 }),
    );
    assert!(none.is_error, "no skin yet");
    run(
        "sampler.control_add",
        json!({ "instrument": 0, "name": "Drive", "kind": "knob", "default": 0.3 }),
    );
    run(
        "sampler.control_add",
        json!({ "instrument": 0, "name": "Hold", "kind": "switch" }),
    );
    let out = run(
        "sampler.skin_set",
        json!({ "instrument": 0, "skin": {
            "width": 300, "height": 160, "background": { "builtin": "background" },
            "widget": [
                { "kind": "knob", "x": 20, "y": 20, "width": 80, "height": 80, "control": "Drive",
                  "image": { "builtin": "knob" } },
                { "kind": "switch", "x": 140, "y": 40, "width": 64, "height": 32, "control": "Hold",
                  "image": { "builtin": "button" } },
                { "kind": "label", "x": 20, "y": 110, "width": 80, "height": 16, "text": "Drive" }
            ] } }),
    );
    assert_eq!(out["results"][0]["result"]["warnings"], json!([]), "{out}");
    let v = value(&a, "get_state", json!({ "view": "controls" }));
    assert_eq!(control(&v, "Hold")["skin"][0]["kind"], "switch", "{v}");
    let img = image(&call(
        &a,
        "snapshot",
        json!({ "kind": "skin", "instrument": 0, "width": 302 }),
    ));
    assert_eq!((img.width, img.height), (302, 186));
    // one undo step takes it away again
    value(&a, "undo_mine", json!({}));
    let p = project_when(&s, "the skin undone", |p| {
        p.instruments
            .get(&ph_core::InstrumentId(0))
            .is_some_and(|i| i.skin.is_none())
    });
    assert!(p.instruments[&ph_core::InstrumentId(0)].skin.is_none());
}

/// A skin survives collect, save_native and load with its images: the same picture each time.
#[test]
fn a_skin_survives_collect_save_and_load_with_its_images() {
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path());
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    let lib = dir.path().join("library");
    let preset = ph_sampler_formats::build::skins::write_ds_skin(&lib).unwrap();
    let run = |id: &str, params: Value| value(&a, "run", json!({ "id": id, "params": params }));
    run(
        "sampler.import",
        json!({ "path": preset.to_string_lossy() }),
    );
    let shot = |i: u32| {
        call(
            &a,
            "snapshot",
            json!({ "kind": "skin", "instrument": i, "theme": "neon-slate", "width": 482 }),
        )
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Image(p) => Some(p.clone()),
            _ => None,
        })
        .unwrap()
    };
    let linked = shot(0);

    // collect: the images move into the instrument folder, ui_folder goes
    run("sampler.collect", json!({ "instrument": 0 }));
    let p = project_when(&s, "the collected instrument", |p| {
        p.instruments
            .get(&ph_core::InstrumentId(0))
            .is_some_and(|i| i.ui_folder.is_none())
    });
    let inst = &p.instruments[&ph_core::InstrumentId(0)];
    assert_eq!(inst.ui_folder, None);
    let folder = inst.folder.clone().expect("collected into a folder");
    assert!(
        dir.path()
            .join(&folder)
            .join("ui/images/knob.png")
            .is_file()
    );
    assert!(
        ph_core::skin_warnings(inst).is_empty(),
        "{:?}",
        ph_core::skin_warnings(inst)
    );
    assert!(shot(0) == linked, "the same picture after collect");

    // save_native writes ui/skin.toml beside the images; load reads it back
    run(
        "sampler.save_native",
        json!({ "instrument": 0, "path": "native/Keys" }),
    );
    let saved = dir.path().join("native/Keys");
    assert!(saved.join("ui/skin.toml").is_file());
    assert!(saved.join("ui/images/on.png").is_file());
    let out = run("sampler.load", json!({ "path": "native/Keys" }));
    let i = out["results"][0]["result"]["instrument"].as_u64().unwrap() as u32;
    assert_eq!(out["results"][0]["result"]["warnings"], json!([]), "{out}");
    let p = project_when(&s, "the loaded instrument", |p| {
        p.instruments.contains_key(&ph_core::InstrumentId(i))
    });
    let loaded = &p.instruments[&ph_core::InstrumentId(i)];
    assert_eq!(loaded.skin, p.instruments[&ph_core::InstrumentId(0)].skin);
    assert!(
        !loaded.ui.iter().any(|f| f == ph_core::SKIN_FILE),
        "skin.toml is read, not listed"
    );
    assert!(shot(i) == linked, "the same picture after save and load");
}
