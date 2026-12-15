//! Beast Sampler agent features (M3/T7) through the agent core: the completed `zones` view and
//! its playing guide, the `zone_map` snapshot, the `report` view behind
//! `beast-studio://instrument/<id>/report`, sampler lines in the musical diff and in
//! `while_you_worked`, and keyswitches and kits left out of the key and chord analysis.

use super::*;
use crate::agent::Block;
use ph_commands::{Grant, Scope};
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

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
        Project::empty("sampler"),
    )
    .unwrap()
}

fn wait_for(mut cond: impl FnMut() -> bool, what: &str) {
    let t = Instant::now();
    while !cond() {
        assert!(t.elapsed() < Duration::from_secs(20), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn tone(path: &Path, hz: f32, secs: f32) {
    let n = (48_000.0 * secs) as usize;
    let x: Vec<f32> = (0..n)
        .map(|i| (i as f32 * hz * std::f32::consts::TAU / 48_000.0).sin() * 0.3)
        .collect();
    ph_formats::encode::write_wav(path, &[x], 48_000, ph_formats::encode::WavFormat::Float32)
        .unwrap();
}

/// A small strings patch: two keyswitched articulations, two velocity layers, a release
/// group, and a staccato forte zone that stops at B4.
fn write_strings(dir: &Path) -> std::path::PathBuf {
    let lib = dir.join("incoming/strings");
    std::fs::create_dir_all(&lib).unwrap();
    for (n, s) in [
        ("sus_p.wav", 1.0),
        ("sus_f.wav", 1.0),
        ("rel.wav", 0.2),
        ("stac_p.wav", 0.3),
        ("stac_f.wav", 0.3),
    ] {
        tone(&lib.join(n), 261.63, s);
    }
    let sfz = lib.join("strings.sfz");
    std::fs::write(
        &sfz,
        "<global> sw_lokey=24 sw_hikey=25 sw_default=24\n\
         <master> sw_last=24 sw_label=Sustain\n\
         <group> lokey=36 hikey=84 pitch_keycenter=60 hivel=80\n<region> sample=sus_p.wav\n\
         <group> lokey=36 hikey=84 pitch_keycenter=60 lovel=81\n<region> sample=sus_f.wav\n\
         <group> lokey=36 hikey=84 pitch_keycenter=60 trigger=release\n<region> sample=rel.wav\n\
         <master> sw_last=25 sw_label=Staccato\n\
         <group> pitch_keycenter=60\n\
         <region> sample=stac_p.wav lokey=36 hikey=84 hivel=80\n\
         <region> sample=stac_f.wav lokey=36 hikey=71 lovel=81\n",
    )
    .unwrap();
    sfz
}

fn call(a: &Agent, tool: &str, args: Value) -> ToolOutput {
    let out = a.call("claude", tool, args.clone());
    assert!(!out.is_error, "{tool} {args}: {:?}", out.blocks);
    out
}

fn texts(o: &ToolOutput) -> String {
    o.blocks
        .iter()
        .filter_map(|b| match b {
            Block::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn an_agent_reads_sees_and_edits_a_haus_instrument() {
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path());
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    let sfz = write_strings(dir.path());
    let out = call(
        &a,
        "run",
        json!({ "id": "sampler.import", "params": { "path": sfz.to_string_lossy(), "collect": true } }),
    );
    let v = out.value().unwrap();
    assert_eq!(v["results"][0]["result"]["zones"], 5, "{v}");
    let changes = v["changes"].to_string();
    assert!(
        changes.contains("added instrument strings (id 0): 5 zones in 4 groups, C2-C6"),
        "{changes}"
    );

    // the zones view: a guide in the catalogue's shape, and the gap the import left
    let z = call(
        &a,
        "get_state",
        json!({ "view": "zones", "args": { "instrument": 0 } }),
    )
    .value()
    .unwrap();
    let inst = &z["instruments"][0];
    let guide = inst["guide_text"].as_str().unwrap();
    assert!(
        guide.contains("plays C2-C6 (36-84)")
            && guide.contains("keyswitches C1 (24) Sustain, C#1 (25) Staccato"),
        "{guide}"
    );
    assert!(guide.contains("no zone on C5-C6"), "{guide}");
    let stac = inst["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["articulation_names"] == json!(["Staccato"]))
        .expect("a staccato group")
        .clone();
    let forte = stac["zones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|z| z["text"].as_str().unwrap().ends_with("stac_f.wav"))
        .unwrap()
        .clone();
    assert_eq!(forte["keys"], json!([36, 71]));

    // the zone map, as an image
    let shot = call(
        &a,
        "snapshot",
        json!({ "kind": "zone_map", "instrument": 0 }),
    );
    let caption = texts(&shot);
    assert!(
        caption.contains("zone map of strings: 5 zones in 4 groups over C2-C6")
            && caption.contains("keyswitches C1 Sustain, C#1 Staccato"),
        "{caption}"
    );
    let png = shot
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Image(p) => Some(p.clone()),
            _ => None,
        })
        .expect("an image");
    assert_eq!(&png[1..4], b"PNG");
    assert!(
        a.call(
            "claude",
            "snapshot",
            json!({ "kind": "zone_map", "instrument": 9 })
        )
        .is_error
    );

    // the report view (the instrument report resource reads it)
    let r = call(
        &a,
        "get_state",
        json!({ "view": "report", "args": { "instrument": 0 } }),
    )
    .value()
    .unwrap();
    assert_eq!(r["source"]["format"], "sfz", "{r}");
    assert!(
        r["import_report"]
            .as_str()
            .is_some_and(|m| m.contains("strings.sfz")),
        "{r}"
    );
    assert!(r["guide_text"].as_str().unwrap().contains("Staccato"));
    assert!(
        a.call(
            "claude",
            "get_state",
            json!({ "view": "report", "args": {} })
        )
        .is_error
    );

    // the agent fixes the gap: the diff names the zone and its new place
    let moved = call(
        &a,
        "run",
        json!({ "id": "sampler.zone_move", "params": { "instrument": 0, "zones": [forte["id"]], "keys": [36, 84] } }),
    )
    .value()
    .unwrap();
    assert_eq!(
        moved["changes"],
        json!(["strings: moved zone stac_f.wav to C2-C6 vel 81-127"]),
        "{moved}"
    );

    // a person changes a velocity split: the agent hears about it in while_you_worked
    let sus_p = inst["groups"][0]["zones"][0]["id"].as_u64().unwrap();
    s.run(
        &Caller::human(),
        "sampler.zone_move",
        json!({ "instrument": 0, "zones": [sus_p], "velocity": [0, 64] }),
    )
    .unwrap();
    let mut seen = String::new();
    wait_for(
        || {
            let o = a.call("claude", "get_state", json!({ "view": "transport" }));
            seen = texts(&o);
            seen.contains("while_you_worked")
        },
        "the person's edit reaches the agent",
    );
    assert!(
        seen.contains("strings: moved zone sus_p.wav to C2-C6 vel 0-64"),
        "{seen}"
    );
}

#[test]
fn keyswitches_and_kits_stay_out_of_the_key_and_chords() {
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path());
    let who = Caller::agent("claude", Grant(vec![Scope::Full]));
    let run = |cmd: &str, p: Value| s.run(&who, cmd, p).unwrap().result;
    // a strings instrument with a keyswitch on C#1, and a kit on scattered keys
    run("sampler.new", json!({ "name": "Strings" }));
    run(
        "sampler.zone_add",
        json!({ "instrument": 0, "zones": [{ "group": 0, "sample": "s.wav", "root_key": 60, "keys": [36, 84] }] }),
    );
    run(
        "sampler.keyswitch_set",
        json!({ "instrument": 0, "name": "Staccato", "trigger": { "kind": "key", "key": 25 } }),
    );
    run("sampler.new", json!({ "name": "Kit" }));
    run(
        "sampler.zone_add",
        json!({ "instrument": 1, "zones": [
            { "group": 1, "sample": "kick.wav", "root_key": 36, "keys": [36, 36] },
            { "group": 1, "sample": "snare.wav", "root_key": 38, "keys": [38, 38] },
            { "group": 1, "sample": "hat.wav", "root_key": 42, "keys": [42, 42] }] }),
    );
    let pat = run("pattern.add", json!({ "name": "A" }))["pattern"].clone();
    // A minor triads, with a C#1 keyswitch on the strings and kit hits on C2, D2 and F#2
    let mut notes = vec![json!({ "key": 25, "start": 0, "length": 120 })];
    for k in [57, 60, 64] {
        notes.push(json!({ "key": k, "start": 0, "length": 3840 }));
    }
    run(
        "note.add",
        json!({ "pattern": pat, "channel": 0, "notes": notes }),
    );
    let hits: Vec<Value> = [36, 38, 42, 36, 42]
        .iter()
        .enumerate()
        .map(|(i, k)| json!({ "key": k, "start": i * 480, "length": 240 }))
        .collect();
    run(
        "note.add",
        json!({ "pattern": pat, "channel": 1, "notes": hits }),
    );
    let p = s.session.project().unwrap();
    let notes =
        ph_analysis::music::pattern_notes(&p, ph_core::PatternId(pat.as_u64().unwrap() as u32));
    let pitched = views::pitched_only(&p, notes);
    let keys: Vec<u8> = pitched.iter().map(|n| n.key).collect();
    assert_eq!(keys, vec![57, 60, 64]);
    let v = views::pattern_view(&p, &json!({})).unwrap().to_string();
    assert!(v.contains("Am"), "{v}");
}

#[test]
fn instrument_report_uris_name_an_instrument() {
    use crate::mcp::{INSTRUMENT_REPORT_TEMPLATE, instrument_report_id};
    assert_eq!(
        instrument_report_id("beast-studio://instrument/12/report"),
        Some(12)
    );
    // the scheme from before the rename is an alias
    assert_eq!(
        instrument_report_id("patternhaus://instrument/12/report"),
        Some(12)
    );
    assert_eq!(
        instrument_report_id("beast-studio://instrument/x/report"),
        None
    );
    assert_eq!(instrument_report_id("beast-studio://instrument/3"), None);
    assert_eq!(
        instrument_report_id(&INSTRUMENT_REPORT_TEMPLATE.replace("{id}", "7")),
        Some(7)
    );
}

// ------------------------------------------------------------------------------ M3/T8

/// Contiguous stretches of sound in a file (above -40 dBFS, gaps of 100 ms or more split).
fn sound_segments(path: &Path) -> usize {
    let d = ph_formats::decode::decode_file(path).unwrap();
    let gap = (0.1 * d.sample_rate) as usize;
    let (mut segments, mut quiet) = (0usize, gap);
    for i in 0..d.frames() {
        let loud = d.channels.iter().any(|c| c[i].abs() > 0.01);
        if loud {
            if quiet >= gap {
                segments += 1;
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    segments
}

#[test]
fn an_agent_routes_a_groups_output_to_an_insert_and_hears_the_difference() {
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path());
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    let lib = dir.path().join("incoming/duo");
    std::fs::create_dir_all(&lib).unwrap();
    tone(&lib.join("main.wav"), 261.63, 0.3);
    tone(&lib.join("aux.wav"), 392.0, 0.3);
    let sfz = lib.join("duo.sfz");
    std::fs::write(
        &sfz,
        "<region> sample=main.wav key=60\n<region> sample=aux.wav key=62 output=1\n",
    )
    .unwrap();
    let out = call(
        &a,
        "run",
        json!({ "id": "sampler.import", "params": { "path": sfz.to_string_lossy(), "collect": true } }),
    );
    let ch = out.value().unwrap()["results"][0]["result"]["channel"].clone();
    let run = |id: &str, params: Value| {
        call(&a, "run", json!({ "id": id, "params": params }));
    };
    run("pattern.add", json!({}));
    run(
        "note.add",
        json!({ "pattern": 0, "channel": ch, "notes": [
            { "key": 60, "start": 0, "length": 480 },
            { "key": 62, "start": 1920, "length": 480 }
        ] }),
    );
    run(
        "playlist.add_clip",
        json!({ "track": 0, "pattern": 0, "start": 0 }),
    );
    let export = |name: &str| {
        run(
            "file.export_audio",
            json!({ "path": format!("samples/{name}.wav"), "bit_depth": 32, "include_tail": false }),
        );
        sound_segments(&dir.path().join(format!("samples/{name}.wav")))
    };
    assert_eq!(export("plain"), 2, "both groups sound with no routing");

    // the aux output goes to insert 1, which is muted: only the main group is left
    call(
        &a,
        "route_channel",
        json!({ "channel": ch, "port": 1, "insert": 1 }),
    );
    run("mixer.set_mute", json!({ "insert": 1, "muted": true }));
    assert_eq!(
        export("muted"),
        1,
        "the routed output is silenced by its insert"
    );
    let st = call(&a, "get_state", json!({ "view": "channels" }))
        .value()
        .unwrap()
        .to_string();
    assert!(
        st.contains("out 2 -> insert 1"),
        "the channel view lists the routing: {st}"
    );

    // unmuted again, and reset to follow the channel's insert
    run("mixer.set_mute", json!({ "insert": 1, "muted": false }));
    assert_eq!(export("unmuted"), 2);
    call(&a, "route_channel", json!({ "channel": ch, "port": 1 }));
    run("mixer.set_mute", json!({ "insert": 1, "muted": true }));
    assert_eq!(
        export("reset"),
        2,
        "a port without a route follows the channel's insert"
    );
}

/// M3b/T0: controls and the script through the agent: `get_state { view: controls }` lists
/// a control with its automation param and the script. Since M3b/T3 a saved Luau script
/// runs: it adds one block of live latency and `sampler.script_log` reports its instance.
#[test]
fn the_controls_view_and_script_log_report_controls_and_the_script() {
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path());
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    let sfz = write_strings(dir.path());
    call(
        &a,
        "run",
        json!({ "id": "sampler.import", "params": { "path": sfz.to_string_lossy() } }),
    );
    call(
        &a,
        "run",
        json!({ "id": "sampler.control_add", "params": {
            "instrument": 0, "name": "Level", "kind": "knob", "default": 0.8 } }),
    );
    call(
        &a,
        "run",
        json!({ "id": "sampler.script_set", "params": {
            "instrument": 0, "source": "function on_note(e) end" } }),
    );
    let v = call(
        &a,
        "get_state",
        json!({ "view": "controls", "args": { "instrument": 0 } }),
    )
    .value()
    .unwrap();
    let inst = &v["instruments"][0];
    assert_eq!(inst["controls"][0]["name"], "Level", "{v}");
    assert_eq!(inst["controls"][0]["param"], "ctl.0", "{v}");
    assert_eq!(inst["controls"][0]["value"], json!(0.8f32), "{v}");
    assert_eq!(inst["script"]["language"], "luau", "{v}");
    assert_eq!(inst["script"]["runs"], true, "{v}");
    assert_eq!(inst["latency_frames"], 256, "one block: {v}");
    assert_eq!(v["script_underruns"], 0, "{v}");
    let log = call(
        &a,
        "run",
        json!({ "id": "sampler.script_log", "params": { "instrument": 0 } }),
    )
    .value()
    .unwrap();
    let instances = &log["results"][0]["result"]["instances"];
    assert_eq!(instances.as_array().map(Vec::len), Some(1), "{log}");
    assert_eq!(instances[0]["running"], true, "{log}");
}

/// The `channels` of a float WAV the render tool wrote.
fn read_render(out: &ToolOutput) -> Vec<Vec<f32>> {
    let v = out.value().unwrap();
    let path = v["path"].as_str().unwrap_or_else(|| panic!("{v}"));
    ph_formats::decode::decode_file(Path::new(path))
        .unwrap()
        .channels
}

/// M3b acceptance criterion 1, the Luau half (M3b/T3): an agent loads a generated native
/// instrument with a Luau script (the strum example), changes one line with
/// `sampler.script_set`, reads `sampler.script_log`, writes a 16-bar part and renders it.
/// The oracle is the same part played unscripted with the chord notes the script should add
/// written out: the two renders are the same, so the script's notes are all there, on time.
#[test]
fn an_agent_scripts_a_native_instrument_and_the_render_matches_the_oracle() {
    use ph_sampler_formats::build::examples::{Example, write_example};
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path());
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    let folder = write_example(Example::Strum, &dir.path().join("lib")).unwrap();
    call(&a, "set_tempo", json!({ "bpm": 120.0 }));
    let loaded = call(
        &a,
        "run",
        json!({ "id": "sampler.load", "params": { "path": folder.to_string_lossy() } }),
    )
    .value()
    .unwrap();
    let r = &loaded["results"][0]["result"];
    let (inst, ch) = (r["instrument"].clone(), r["channel"].clone());
    let log = |a: &Agent| {
        call(
            a,
            "run",
            json!({ "id": "sampler.script_log", "params": { "instrument": inst } }),
        )
        .value()
        .unwrap()["results"][0]["result"]
            .clone()
    };
    let mut l = Value::Null;
    wait_for(
        || {
            l = log(&a);
            l["instances"][0]["running"] == true
        },
        "the script runs",
    );
    assert!(
        l.to_string().contains("strum: one string every 720 frames"),
        "{l}"
    );

    // one line changed: a string every 1000 frames (40 ticks at 120 BPM)
    let src = Example::Strum
        .script()
        .replace("local STRUM = ms(15)", "local STRUM = 1000");
    assert_ne!(src, Example::Strum.script());
    call(
        &a,
        "run",
        json!({ "id": "sampler.script_set", "params": { "instrument": inst, "source": src } }),
    );
    wait_for(
        || {
            l = log(&a);
            l.to_string().contains("one string every 1000 frames")
        },
        "the edited script runs",
    );
    assert_eq!(l["instances"][0]["running"], true, "{l}");
    assert_eq!(l["errors"], json!([]), "{l}");

    // a 16-bar part: a root every half bar (I, IV, V, ii in C)
    let pat = call(&a, "add_pattern", json!({ "name": "Part" }))
        .value()
        .unwrap()["results"][0]["result"]["pattern"]
        .clone();
    let roots = [48u64, 53, 55, 50];
    let part: Vec<(u64, u64, u64)> = (0..32)
        .map(|i| (roots[i as usize % 4], i * 1920, 1800))
        .collect();
    let notes = |n: &[(u64, u64, u64)]| -> Vec<Value> {
        n.iter()
            .map(|(k, t, l)| json!({ "key": k, "start": t, "length": l, "velocity": 0.75 }))
            .collect()
    };
    call(
        &a,
        "add_notes",
        json!({ "pattern": pat, "channel": ch, "notes": notes(&part) }),
    );
    call(
        &a,
        "add_clip",
        json!({ "track": 0, "pattern": pat, "start": 0 }),
    );
    let args = |name: &str| json!({ "name": name, "format": "wav", "bit_depth": 32 });
    let scripted = read_render(&call(&a, "render", args("scripted")));

    // the oracle: no script, the chord written out (third, fifth and octave, 40 ticks apart)
    call(
        &a,
        "run",
        json!({ "id": "sampler.script_set", "params": { "instrument": inst, "remove": true } }),
    );
    let chord: Vec<(u64, u64, u64)> = part
        .iter()
        .flat_map(|&(k, t, l)| {
            [4u64, 7, 12].into_iter().enumerate().map(move |(i, step)| {
                let at = 40 * (i as u64 + 1);
                (k + step, t + at, l - at)
            })
        })
        .collect();
    let roots_only = read_render(&call(&a, "render", args("roots")));
    call(
        &a,
        "add_notes",
        json!({ "pattern": pat, "channel": ch, "notes": notes(&chord) }),
    );
    let oracle = read_render(&call(&a, "render", args("oracle")));

    assert_eq!(scripted[0].len(), oracle[0].len());
    assert!(scripted[0].len() >= 16 * 2 * 48_000, "16 bars at 120 BPM");
    let diff = scripted
        .iter()
        .zip(&oracle)
        .flat_map(|(x, y)| x.iter().zip(y).map(|(a, b)| (a - b).abs()))
        .fold(0f32, f32::max);
    assert!(
        diff < 1e-5,
        "the scripted render differs from the oracle by {diff}"
    );
    // and the script's notes are what makes it: without them it is another render
    let missing = scripted[0]
        .iter()
        .zip(&roots_only[0])
        .map(|(a, b)| (a - b).abs())
        .fold(0f32, f32::max);
    assert!(missing > 0.05, "{missing}");
}

/// The three example instruments load and run without a script error, render the same
/// twice (humanize draws from the seeded stream) and sound different from the same part
/// played unscripted.
#[test]
fn the_example_instruments_run_and_render_deterministically() {
    use ph_sampler_formats::build::examples::{Example, write_example};
    for ex in Example::ALL {
        let dir = tempfile::tempdir().unwrap();
        let s = studio(dir.path());
        let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
        let folder = write_example(ex, &dir.path().join("lib")).unwrap();
        call(&a, "set_tempo", json!({ "bpm": 120.0 }));
        let r = call(
            &a,
            "run",
            json!({ "id": "sampler.load", "params": { "path": folder.to_string_lossy() } }),
        )
        .value()
        .unwrap()["results"][0]["result"]
            .clone();
        let pat = call(&a, "add_pattern", json!({ "name": "Part" }))
            .value()
            .unwrap()["results"][0]["result"]["pattern"]
            .clone();
        // overlapping notes (legato transitions) and short ones (humanize's early releases)
        let notes: Vec<Value> = (0..16u64)
            .map(|i| {
                json!({ "key": 55 + (i * 5) % 12, "start": i * 480,
                        "length": if i % 4 == 3 { 30 } else { 720 }, "velocity": 0.8 })
            })
            .collect();
        call(
            &a,
            "add_notes",
            json!({ "pattern": pat, "channel": r["channel"], "notes": notes }),
        );
        call(
            &a,
            "add_clip",
            json!({ "track": 0, "pattern": pat, "start": 0 }),
        );
        let args = |name: &str| json!({ "name": name, "format": "wav", "bit_depth": 32 });
        let one = read_render(&call(&a, "render", args("one")));
        let two = read_render(&call(&a, "render", args("two")));
        assert_eq!(one, two, "{}: deterministic", ex.name());
        let l = call(
            &a,
            "run",
            json!({ "id": "sampler.script_log", "params": { "instrument": r["instrument"] } }),
        )
        .value()
        .unwrap()["results"][0]["result"]
            .clone();
        assert_eq!(l["errors"], json!([]), "{}: {l}", ex.name());
        assert!(
            !l["instances"].to_string().contains("\"error\""),
            "{}: {l}",
            ex.name()
        );
        call(
            &a,
            "run",
            json!({ "id": "sampler.script_set", "params": { "instrument": r["instrument"], "remove": true } }),
        );
        let plain = read_render(&call(&a, "render", args("plain")));
        let d = one[0]
            .iter()
            .zip(&plain[0])
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        assert!(
            d > 0.01,
            "{}: the script changes the sound ({d})",
            ex.name()
        );
    }
}

/// M3b/T5, persistence end to end: a running KSP instance reports its persistent widget
/// (engine → `script_status`), `sampler.script_persist` writes it into the model once, and a
/// fresh instance (after `sampler.script_set`) starts from the saved value.
#[test]
fn a_ksp_persistent_value_is_written_back_and_restored() {
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path());
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    let sfz = write_strings(dir.path());
    call(
        &a,
        "run",
        json!({ "id": "sampler.import", "params": { "path": sfz.to_string_lossy() } }),
    );
    let set = |a: &Agent, src: &str| {
        call(
            a,
            "run",
            json!({ "id": "sampler.script_set", "params": {
                "instrument": 0, "language": "ksp", "source": src } }),
        );
    };
    let run = |a: &Agent, id: &str| {
        call(a, "run", json!({ "id": id, "params": { "instrument": 0 } }))
            .value()
            .unwrap()["results"][0]["result"]
            .clone()
    };
    set(
        &a,
        "on init\n  declare ui_knob $Tone (0, 100, 1)\n  make_persistent($Tone)\n  $Tone := 42\nend on\n",
    );
    let mut out = Value::Null;
    wait_for(
        || {
            out = run(&a, "sampler.script_persist");
            out["written"] == true
        },
        "the instance reports $Tone",
    );
    assert_eq!(out["persistent"]["Tone"], json!(42), "{out}");
    assert_eq!(
        run(&a, "sampler.script_persist")["written"],
        false,
        "the same values are not written twice"
    );

    // a new script text keeps the saved values; its instance restores them after on init
    set(
        &a,
        "on init\n  declare ui_knob $Tone (0, 100, 1)\n  make_persistent($Tone)\nend on\non persistence_changed\n  message(\"tone \" & $Tone)\nend on\n",
    );
    let mut log = Value::Null;
    let t = Instant::now();
    while !log.to_string().contains("tone 42") {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "the restored value: {log}"
        );
        std::thread::sleep(Duration::from_millis(10));
        log = run(&a, "sampler.script_log");
    }
}
