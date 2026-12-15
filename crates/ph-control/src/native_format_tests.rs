//! M3b criterion 6 in one test (M3b/T7): an instrument with a Luau script, controls and a
//! skin (with its own images) saves to the native format and reopens identically, model and
//! sound; and a version-1 instrument file (the M3 docs example, hand-written) migrates and
//! renders identically after a version-2 resave. Renders run the real Luau engine (this
//! crate builds ph-engine with `luau`).

use ph_core::*;
use ph_engine::{PlayMode, RenderSettings};
use ph_formats::instrument::{load_instrument, save_instrument};
use ph_sampler_formats::build::examples::Example;
use ph_sampler_formats::build::skins::write_native_skin;
use std::path::Path;

fn tone(path: &Path, hz: f32, secs: f32, level: f32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let n = (48_000.0 * secs) as usize;
    let x: Vec<f32> = (0..n)
        .map(|i| (i as f32 * hz * std::f32::consts::TAU / 48_000.0).sin() * level)
        .collect();
    ph_formats::encode::write_wav(path, &[x], 48_000, ph_formats::encode::WavFormat::Float32)
        .unwrap();
}

/// `inst` (kept in the folder `folder`, relative to the project) on one channel, playing
/// `notes` (key, start step, length in steps, velocity) at 120 bpm.
fn song(inst: &HausInstrument, folder: &str, notes: &[(u8, u64, u64, f32)]) -> Project {
    let mut inst = inst.clone();
    inst.folder = Some(folder.into());
    let mut e = Edit::new(&Project::empty("native"));
    let i = e.add_instrument(inst).unwrap();
    let ch = e
        .add_channel(
            "Keys",
            InstrumentSpec::MultiSampler {
                library: None,
                instrument: Some(i),
                params: Default::default(),
            },
        )
        .unwrap();
    let pat = e.add_pattern("Part").unwrap();
    for &(key, start, len, v) in notes {
        let mut n = NoteSpec::new(key, start * 240, len * 240);
        n.velocity = v;
        e.add_note(pat, ch, n).unwrap();
    }
    e.add_clip(0, pat, 0).unwrap();
    e.finish().0
}

fn render(p: &Project, dir: &Path) -> Vec<Vec<f32>> {
    let assets = ph_engine::assets::FileResolver::new().with_project_dir(dir);
    ph_engine::render_offline_with(
        p,
        &RenderSettings {
            mode: PlayMode::Song,
            range: Some((0, 8 * 960)),
            sample_rate: 48_000,
            quality: ph_node::Quality::High,
            include_tail: false,
            block_frames: 128,
        },
        &assets,
        None,
    )
    .unwrap()
    .channels
}

fn peak(x: &[Vec<f32>]) -> f32 {
    x.iter().flatten().fold(0.0, |m, v| m.max(v.abs()))
}

/// Copies every file of `from` into `to`, keeping the relative paths.
fn copy_files(from: &Path, to: &Path, files: &[String]) {
    for f in files {
        std::fs::create_dir_all(to.join(f).parent().unwrap()).unwrap();
        std::fs::copy(from.join(f), to.join(f)).unwrap();
    }
}

#[test]
fn scripted_controlled_skinned_instruments_reopen_identically_and_version_1_migrates() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();

    // ---- version 2: a script, controls and a skin with images, saved and reopened
    // the generated skin fixture (four controls, a skin with four PNGs, two keyswitched
    // articulations), given the criterion-1 Luau script (legato, humanize, a harmony note)
    let folder = write_native_skin(dir).unwrap();
    let mut inst = load_instrument(&folder).unwrap();
    assert!(!inst.controls.is_empty() && inst.skin.is_some() && !inst.ui.is_empty());
    inst.script = Some(InstrumentScript::new(
        ScriptLanguage::Luau,
        Example::LegatoHarmony.script(),
    ));
    // one control away from its default, so its value is part of what must survive
    let cutoff = inst
        .controls
        .values_mut()
        .find(|c| c.name == "Cutoff")
        .expect("the fixture's Cutoff knob");
    cutoff.value = cutoff.min + (cutoff.max - cutoff.min) * 0.3;
    save_instrument(&inst, &folder).unwrap();
    let original = load_instrument(&folder).unwrap();
    assert_eq!(
        original, inst,
        "the scripted, skinned instrument as written"
    );

    // save it again into a second folder (with its samples and images) and reopen
    let resaved = dir.join("Resaved");
    save_instrument(&original, &resaved).unwrap();
    let samples: Vec<String> = original
        .zones
        .values()
        .filter_map(|z| match &z.sample {
            SampleRef::File(f) => Some(f.clone()),
            _ => None,
        })
        .collect();
    copy_files(&folder, &resaved, &samples);
    let images: Vec<String> = original
        .ui
        .iter()
        .filter(|f| !f.ends_with("skin.toml"))
        .cloned()
        .collect();
    copy_files(&folder, &resaved, &images);
    let reopened = load_instrument(&resaved).unwrap();
    assert_eq!(reopened, original, "reopens identically (model)");
    for f in ["instrument.toml", "ui/skin.toml"] {
        assert_eq!(
            std::fs::read_to_string(resaved.join(f)).unwrap(),
            std::fs::read_to_string(folder.join(f)).unwrap(),
            "{f} is byte-stable"
        );
    }
    let script = original.script.as_ref().unwrap();
    assert_eq!(
        std::fs::read_to_string(resaved.join(&script.file)).unwrap(),
        std::fs::read_to_string(folder.join(&script.file)).unwrap(),
        "the script file is byte-stable"
    );

    // and sounds identical, with the script running (it adds notes: a harmony)
    let notes = [
        (60, 0, 4, 0.8),
        (64, 4, 4, 0.6),
        (67, 8, 4, 0.9),
        (65, 12, 2, 0.7),
        (64, 14, 2, 0.5),
    ];
    let a = render(&song(&original, "Skinned Pad", &notes), dir);
    let b = render(&song(&reopened, "Resaved", &notes), dir);
    assert!(peak(&a) > 0.05, "it sounds: {}", peak(&a));
    assert_eq!(a, b, "the reopened instrument renders bit-identically");
    let mut plain = original.clone();
    plain.script = None;
    let unscripted = render(&song(&plain, "Skinned Pad", &notes), dir);
    assert_ne!(a, unscripted, "the script ran in both renders");

    // ---- version 1: the M3 file migrates and renders identically after a version-2 resave
    let v1 = dir.join("Felt v1");
    std::fs::create_dir_all(&v1).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../ph-formats/tests/fixtures/m3-instrument/instrument.toml"),
        v1.join("instrument.toml"),
    )
    .unwrap();
    assert!(
        std::fs::read_to_string(v1.join("instrument.toml"))
            .unwrap()
            .contains("version = 1")
    );
    tone(&v1.join("samples/C4_p.wav"), 261.63, 3.0, 0.2);
    tone(&v1.join("samples/C4_f.wav"), 261.63, 3.0, 0.5);
    let old = load_instrument(&v1).unwrap();
    assert!(old.controls.is_empty() && old.script.is_none() && old.skin.is_none());
    let v2 = dir.join("Felt v2");
    save_instrument(&old, &v2).unwrap();
    assert!(
        std::fs::read_to_string(v2.join("instrument.toml"))
            .unwrap()
            .contains("version = 2")
    );
    copy_files(
        &v1,
        &v2,
        &["samples/C4_p.wav".into(), "samples/C4_f.wav".into()],
    );
    let new = load_instrument(&v2).unwrap();
    assert_eq!(new, old, "the migrated model");
    let felt = [(60, 0, 8, 0.4), (62, 8, 8, 0.9), (64, 16, 8, 0.7)];
    let from_v1 = render(&song(&old, "Felt v1", &felt), dir);
    let from_v2 = render(&song(&new, "Felt v2", &felt), dir);
    assert!(peak(&from_v1) > 0.05, "it sounds: {}", peak(&from_v1));
    assert_eq!(
        from_v1, from_v2,
        "the version-1 instrument renders identically"
    );
}
