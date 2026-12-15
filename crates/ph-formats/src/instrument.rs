//! The native Beast Sampler instrument format (M3): a folder with `instrument.toml`.
//!
//! ```text
//! <Name>/
//!   instrument.toml   the zone map and settings (this module)
//!   samples/          audio files the zones play (paths in instrument.toml are relative
//!                     to the folder: `samples/C4.wav`)
//!   ui/               skin files (M3b): listed in `ui = [...]`, kept as they are; the
//!                     skin format (M3b/T4) reads them
//!   scripts/          the instrument's script (M3b): the file `[script] file` names
//! ```
//!
//! Version 2 (M3b) adds `[script]`, `ui` and `[[control]]`; a version 1 file loads
//! unchanged (the migration only bumps the number) and plays exactly as before.
//!
//! Every key, type, unit, default and version is documented in
//! `docs/formats/haus-instrument.md`. The file is versioned on its own
//! ([`INSTRUMENT_FILE_VERSION`]); older versions are migrated on load, newer ones refused.
//!
//! The file holds the [`HausInstrument`] model without project-specific data: no
//! instrument id and no `folder` (the folder is wherever the file is). Group ids are the
//! file's own (zones and modulation routes refer to them), and so are zone ids.
//! Importing into a project (`Edit::add_instrument`) gives everything fresh project ids.

use crate::{FormatError, FormatResult};
use ph_core::{
    Articulation, Control, Group, HausInstrument, ImportNote, InstrumentId, InstrumentScript,
    InstrumentSettings, InstrumentSource, ModRoute, SKIN_FILE, SampleRef, ScriptLanguage, Zone,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const INSTRUMENT_FILE: &str = "instrument.toml";
pub const INSTRUMENT_SAMPLES_DIR: &str = "samples";
/// Skin files (M3b).
pub const INSTRUMENT_UI_DIR: &str = "ui";
/// Script files (M3b).
pub const INSTRUMENT_SCRIPTS_DIR: &str = "scripts";
/// The value of the file's `format` key.
pub const INSTRUMENT_FORMAT_NAME: &str = "patternhaus-instrument";
/// Current version of `instrument.toml`.
pub const INSTRUMENT_FILE_VERSION: u32 = 2;

/// The `[script]` table: which file in `scripts/` holds the script, and its language. The
/// text itself lives in that file, never in `instrument.toml`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScriptManifest {
    language: ScriptLanguage,
    file: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    persistent: BTreeMap<String, serde_json::Value>,
}

/// The saved form. Field order is the file's key order.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InstrumentFile {
    format: String,
    version: u32,
    name: String,
    #[serde(default)]
    settings: InstrumentSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<InstrumentSource>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    extra: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ui: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    script: Option<ScriptManifest>,
    #[serde(default, rename = "import_note", skip_serializing_if = "Vec::is_empty")]
    import_notes: Vec<ImportNote>,
    #[serde(
        default,
        rename = "articulation",
        skip_serializing_if = "Vec::is_empty"
    )]
    articulations: Vec<Articulation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    modulation: Vec<ModRoute>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    group: Vec<Group>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    zone: Vec<Zone>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    control: Vec<Control>,
}

fn invalid(m: impl Into<String>) -> FormatError {
    FormatError::Invalid(m.into())
}

/// One migration step of `instrument.toml`: upgrades version `n` to `n + 1` in place.
type Migration = fn(&mut toml::Table) -> FormatResult<()>;

/// `MIGRATIONS[n - 1]` upgrades version `n` to `n + 1`.
const MIGRATIONS: &[Migration] = &[v1_to_v2];

/// Version 2 (M3b) only adds keys (`ui`, `[script]`, `[[control]]`), all optional, and adds
/// variants (`first`/`legato` triggers, the `amplitude` route target, `cc_trigger`) no
/// version 1 file uses: a version 1 file is a valid version 2 file. A version 1 file that
/// already has a version 2 key is refused, so the version number keeps meaning something.
fn v1_to_v2(table: &mut toml::Table) -> FormatResult<()> {
    for key in ["ui", "script", "control"] {
        if table.contains_key(key) {
            return Err(invalid(format!(
                "instrument.toml version 1 cannot have `{key}` (version 2 key)"
            )));
        }
    }
    Ok(())
}

fn migrate(table: &mut toml::Table) -> FormatResult<()> {
    match table.get("format").and_then(|v| v.as_str()) {
        Some(INSTRUMENT_FORMAT_NAME) => {}
        Some(other) => {
            return Err(invalid(format!(
                "not a Beast Studio instrument (format = {other:?})"
            )));
        }
        None => return Err(invalid("instrument.toml has no `format` key")),
    }
    let found = table
        .get("version")
        .and_then(|v| v.as_integer())
        .ok_or_else(|| invalid("instrument.toml has no `version`"))?;
    if found < 1 {
        return Err(FormatError::BadVersion(found.max(0) as u64));
    }
    if found > INSTRUMENT_FILE_VERSION as i64 {
        return Err(FormatError::TooNew {
            found: found as u64,
            supported: INSTRUMENT_FILE_VERSION,
        });
    }
    for v in found..INSTRUMENT_FILE_VERSION as i64 {
        let step = MIGRATIONS
            .get(v as usize - 1)
            .ok_or(FormatError::BadVersion(v as u64))?;
        step(table)?;
        table.insert("version".into(), toml::Value::Integer(v + 1));
    }
    Ok(())
}

/// Parses `instrument.toml` text into an instrument (id 0, no folder), migrating and checking
/// it. Never panics on any input. A script's text is in its own file, which this does not
/// read: the script comes back with empty `source` ([`load_instrument`] fills it).
pub fn instrument_from_toml(text: &str) -> FormatResult<HausInstrument> {
    let mut table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| invalid(format!("instrument.toml: {}", e.message())))?;
    migrate(&mut table)?;
    let file: InstrumentFile = toml::Value::Table(table)
        .try_into()
        .map_err(|e: toml::de::Error| invalid(format!("instrument.toml: {}", e.message())))?;
    let mut inst = HausInstrument::new(&file.name);
    inst.settings = file.settings;
    inst.source = file.source;
    inst.extra = file.extra;
    inst.ui = file.ui;
    inst.script = file.script.map(|m| InstrumentScript {
        language: m.language,
        file: m.file,
        source: String::new(),
        persistent: m.persistent,
    });
    inst.import_notes = file.import_notes;
    inst.articulations = file.articulations;
    inst.modulation = file.modulation;
    for g in file.group {
        if inst.groups.insert(g.id, g.clone()).is_some() {
            return Err(invalid(format!("group {} appears twice", g.id)));
        }
    }
    for z in file.zone {
        let id = z.id;
        if inst.zones.insert(id, z).is_some() {
            return Err(invalid(format!("zone {id} appears twice")));
        }
    }
    for c in file.control {
        let id = c.id;
        if inst.controls.insert(id, c).is_some() {
            return Err(invalid(format!("control {id} appears twice")));
        }
    }
    check(&inst)?;
    Ok(inst)
}

/// The exact text `instrument.toml` holds for `inst`. Fails if a zone plays a project
/// registry sample (only files inside the instrument folder can be saved) or the
/// instrument breaks a model invariant. Saving the same instrument twice gives the same
/// bytes. The script's text is not in it ([`save_instrument`] writes it to its file).
pub fn instrument_to_toml(inst: &HausInstrument) -> FormatResult<String> {
    check(inst)?;
    let file = InstrumentFile {
        format: INSTRUMENT_FORMAT_NAME.into(),
        version: INSTRUMENT_FILE_VERSION,
        name: inst.name.clone(),
        settings: inst.settings.clone(),
        source: inst.source.clone(),
        extra: inst.extra.clone(),
        ui: written_ui(inst),
        script: inst.script.as_ref().map(|s| ScriptManifest {
            language: s.language,
            file: s.file.clone(),
            persistent: s.persistent.clone(),
        }),
        import_notes: inst.import_notes.clone(),
        articulations: inst.articulations.clone(),
        modulation: inst.modulation.clone(),
        group: inst.groups.values().cloned().collect(),
        zone: inst.zones.values().cloned().collect(),
        control: inst.controls.values().cloned().collect(),
    };
    toml::to_string(&file).map_err(|e| invalid(format!("instrument.toml: {e}")))
}

/// The `ui` list a file holds: the instrument's files, with `ui/skin.toml` first when the
/// instrument has a skin (M3b/T4).
fn written_ui(inst: &HausInstrument) -> Vec<String> {
    let mut ui = inst.ui.clone();
    if inst.skin.is_some() && !ui.iter().any(|u| u == SKIN_FILE) {
        ui.insert(0, SKIN_FILE.into());
    }
    ui
}

/// The model's invariants for a standalone instrument file, plus the file's own rules:
/// zone samples are relative paths inside the folder.
fn check(inst: &HausInstrument) -> FormatResult<()> {
    ph_core::validate_instrument_header(inst)?;
    for g in inst.groups.values() {
        ph_core::validate_group(g)?;
        if let Some(a) = g
            .articulations
            .iter()
            .find(|a| inst.articulation(**a).is_none())
        {
            return Err(invalid(format!(
                "group {} plays missing articulation {a}",
                g.id
            )));
        }
    }
    for z in inst.zones.values() {
        ph_core::validate_zone(z)?;
        if !inst.groups.contains_key(&z.group) {
            return Err(invalid(format!(
                "zone {} is in missing group {}",
                z.id, z.group
            )));
        }
        match &z.sample {
            SampleRef::Registry(s) => {
                return Err(invalid(format!(
                    "zone {} plays project sample {s}; copy it into the instrument's samples/ first",
                    z.id
                )));
            }
            SampleRef::File(p) => check_relative(p)?,
        }
    }
    if let Some(r) = inst
        .modulation
        .iter()
        .find(|r| r.group.is_some_and(|g| !inst.groups.contains_key(&g)))
    {
        return Err(invalid(format!(
            "a modulation route names missing group {}",
            r.group.map_or(0, |g| g.0)
        )));
    }
    for c in inst.controls.values() {
        ph_core::validate_control(c)?;
        ph_core::control_refs_ok(inst, c).map_err(invalid)?;
    }
    if let Some(s) = &inst.script {
        ph_core::validate_script(s)?;
    }
    Ok(())
}

/// A sample path must stay inside the instrument folder: relative, forward slashes, no
/// `..`, no drive or root.
pub fn check_relative(p: &str) -> FormatResult<()> {
    let bad = p.is_empty()
        || p.starts_with('/')
        || p.contains('\\')
        || p.contains(':')
        || p.split('/').any(|c| c == ".." || c.is_empty());
    if bad {
        Err(invalid(format!(
            "sample path {p:?} must be relative to the instrument folder (forward slashes, no ..)"
        )))
    } else {
        Ok(())
    }
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> FormatError + '_ {
    move |source| FormatError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Writes `instrument.toml` into the folder `dir` (created with `samples/` if missing),
/// through a temporary file, so a crash never leaves half a file, and the script's text to
/// its file under `scripts/`. Copying the sample and `ui/` files is the caller's job (the
/// command layer, which knows the project).
pub fn save_instrument(inst: &HausInstrument, dir: &Path) -> FormatResult<PathBuf> {
    let text = instrument_to_toml(inst)?;
    let samples = dir.join(INSTRUMENT_SAMPLES_DIR);
    fs::create_dir_all(&samples).map_err(io(&samples))?;
    if let Some(s) = &inst.script {
        let path = dir.join(&s.file);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(io(parent))?;
        }
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, &s.source).map_err(io(&tmp))?;
        fs::rename(&tmp, &path).map_err(io(&path))?;
    }
    if let Some(skin) = &inst.skin {
        let text = crate::skin::skin_to_toml(skin)?;
        let path = dir.join(SKIN_FILE);
        let parent = path.parent().expect("ui/");
        fs::create_dir_all(parent).map_err(io(parent))?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, text).map_err(io(&tmp))?;
        fs::rename(&tmp, &path).map_err(io(&path))?;
    }
    let target = dir.join(INSTRUMENT_FILE);
    let tmp = dir.join(format!("{INSTRUMENT_FILE}.tmp"));
    fs::write(&tmp, text).map_err(io(&tmp))?;
    fs::rename(&tmp, &target).map_err(io(&target))?;
    Ok(target)
}

/// Loads an instrument from its folder, or from the `instrument.toml` itself. The result
/// has id 0 and no `folder`: the caller sets the folder reference it will resolve samples
/// against (see `docs/formats/haus-instrument.md`).
pub fn load_instrument(path: &Path) -> FormatResult<HausInstrument> {
    load_instrument_with_warnings(path).map(|(i, _)| i)
}

/// [`load_instrument`], with the warnings loading raised. A skin (`ui/skin.toml`, M3b/T4)
/// that cannot be read never fails the load: the file stays one of the instrument's `ui`
/// files (kept as it is), the instrument has no skin, and the reason is a warning.
pub fn load_instrument_with_warnings(path: &Path) -> FormatResult<(HausInstrument, Vec<String>)> {
    let file = if path.is_dir() {
        path.join(INSTRUMENT_FILE)
    } else {
        path.to_path_buf()
    };
    let text = fs::read_to_string(&file).map_err(io(&file))?;
    let mut inst = instrument_from_toml(&text)?;
    inst.id = InstrumentId(0);
    if let Some(s) = &mut inst.script {
        let dir = file.parent().unwrap_or(Path::new("."));
        let path = dir.join(&s.file);
        s.source = fs::read_to_string(&path).map_err(io(&path))?;
        ph_core::validate_script(s)?;
    }
    let mut warnings = Vec::new();
    if let Some(pos) = inst.ui.iter().position(|u| u == SKIN_FILE) {
        let dir = file.parent().unwrap_or(Path::new("."));
        let path = dir.join(SKIN_FILE);
        let read = fs::metadata(&path)
            .map_err(|e| e.to_string())
            .and_then(|m| {
                if m.len() > 4 << 20 {
                    Err("larger than 4 MiB".to_string())
                } else {
                    fs::read_to_string(&path).map_err(|e| e.to_string())
                }
            })
            .and_then(|t| crate::skin::skin_from_toml(&t).map_err(|e| e.to_string()));
        match read {
            Ok((skin, w)) => {
                inst.ui.remove(pos);
                inst.skin = Some(skin);
                warnings.extend(w);
            }
            Err(e) => warnings.push(format!(
                "{SKIN_FILE}: {e}; the instrument shows the generic panel"
            )),
        }
    }
    Ok((inst, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ph_core::*;

    /// An instrument using every part of the model.
    pub(crate) fn full() -> HausInstrument {
        let mut inst = HausInstrument::new("Strings \"Ensemble\"");
        inst.settings.volume_db = -3.0;
        inst.settings.preload_frames = Some(16_384);
        inst.settings.default_articulation = Some(ArticulationId(1));
        inst.source = Some(InstrumentSource {
            format: "sfz".into(),
            file: "strings.sfz".into(),
            importer_version: 1,
        });
        inst.import_notes.push(ImportNote {
            kind: ImportNoteKind::Approximated,
            what: "opcode:fil_type=lpf_6p".into(),
            detail: "6-pole low-pass played as 4-pole".into(),
            count: 3,
        });
        inst.extra
            .insert("ksp.script".into(), "on note\nend on".into());
        for (i, (name, key)) in [("legato", 24u8), ("staccato", 25)].iter().enumerate() {
            inst.articulations.push(Articulation {
                id: ArticulationId(i as u32),
                name: name.to_string(),
                trigger: ArticulationTrigger::Key { key: *key },
                color: None,
            });
        }
        inst.articulations.push(Articulation {
            id: ArticulationId(2),
            name: "tremolo".into(),
            trigger: ArticulationTrigger::Cc {
                controller: 32,
                lo: 0.5,
                hi: 1.0,
            },
            color: Some(0x3366ff),
        });
        let mut g = Group::new("Legato");
        g.id = GroupId(3);
        g.articulations = vec![ArticulationId(0)];
        g.polyphony = Polyphony::Legato;
        g.portamento = 0.08;
        g.filter = Some(Filter {
            kind: FilterKind::LowPass24,
            cutoff: 8000.0,
            resonance: 3.0,
            key_track: 50.0,
            env_depth: 1200.0,
        });
        g.filter_env = Some(Envelope {
            attack: 0.2,
            ..Default::default()
        });
        g.lfos.push(Lfo {
            shape: LfoShape::Triangle,
            rate: 5.5,
            delay: 0.3,
            fade: 0.5,
        });
        g.effects.push(GroupEffect {
            name: "eq".into(),
            params: [("low_gain".to_string(), -2.0)].into(),
            bypass: false,
            mix: 1.0,
        });
        g.output = 2;
        g.voice_limit = Some(16);
        g.stealing = StealMode::Quietest;
        g.extra.insert("dspreset.ui".into(), "<ui/>".into());
        inst.groups.insert(g.id, g);
        let mut s = Group::new("Staccato");
        s.id = GroupId(4);
        s.articulations = vec![ArticulationId(1)];
        s.round_robin = RoundRobinMode::Random;
        inst.groups.insert(s.id, s);
        let mut z = Zone::new(
            GroupId(3),
            SampleRef::File("samples/leg_C4.wav".into()),
            KeyRange { lo: 55, hi: 66 },
            60,
        );
        z.id = ZoneId(10);
        z.velocity = VelRange { lo: 1, hi: 90 };
        z.tune = -1;
        z.fine = 12.5;
        z.looping = Some(ZoneLoop {
            mode: LoopMode::Forward,
            start: 4000,
            end: 90_000,
            crossfade: 1024,
            on_release: LoopRelease::Exit,
        });
        z.cc_conditions.push(CcCondition {
            controller: 64,
            lo: 0.0,
            hi: 0.5,
        });
        z.crossfades.push(Crossfade {
            source: CrossfadeSource::Cc { controller: 1 },
            in_lo: 0.0,
            in_hi: 0.2,
            out_lo: 0.6,
            out_hi: 0.9,
            curve: CrossfadeCurve::Power,
        });
        inst.zones.insert(z.id, z);
        for rr in 0..3u32 {
            let mut z = Zone::new(
                GroupId(4),
                SampleRef::File(format!("samples/stac_C4_rr{rr}.wav")),
                KeyRange { lo: 55, hi: 66 },
                60,
            );
            z.id = ZoneId(20 + rr);
            z.round_robin = Some(rr);
            z.one_shot = true;
            z.reverse = rr == 2;
            inst.zones.insert(z.id, z);
        }
        let mut rel = Zone::new(
            GroupId(4),
            SampleRef::File("samples/rel.wav".into()),
            KeyRange::ALL,
            60,
        );
        rel.id = ZoneId(30);
        rel.trigger = ZoneTrigger::Release;
        rel.release_decay_db = 6.0;
        inst.zones.insert(rel.id, rel);
        inst.modulation.push(ModRoute {
            source: ModSource::Cc { controller: 1 },
            target: ModTarget::Volume,
            depth: 12.0,
            curve: ModCurve::Convex,
            group: Some(GroupId(3)),
        });
        inst.modulation.push(ModRoute {
            source: ModSource::Lfo { index: 0 },
            target: ModTarget::Pitch,
            depth: 15.0,
            curve: ModCurve::Linear,
            group: None,
        });
        inst
    }

    #[test]
    fn round_trips_every_field_and_is_byte_stable() {
        let inst = full();
        let text = instrument_to_toml(&inst).unwrap();
        if std::env::var("PH_PRINT_TOML").is_ok() {
            println!("{text}");
        }
        assert!(text.starts_with("format = \"patternhaus-instrument\"\nversion = 2\n"));
        let back = instrument_from_toml(&text).unwrap();
        assert_eq!(back, inst);
        assert_eq!(instrument_to_toml(&back).unwrap(), text);
    }

    #[test]
    fn folder_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_instrument(&full(), dir.path()).unwrap();
        assert!(path.ends_with(INSTRUMENT_FILE));
        assert!(dir.path().join(INSTRUMENT_SAMPLES_DIR).is_dir());
        assert!(
            !dir.path().join(INSTRUMENT_UI_DIR).exists(),
            "copying ui files is the caller's job"
        );
        assert!(
            !dir.path().join(INSTRUMENT_SCRIPTS_DIR).exists(),
            "no script"
        );
        assert!(!dir.path().join("instrument.toml.tmp").exists());
        assert_eq!(load_instrument(dir.path()).unwrap(), full());
        assert_eq!(load_instrument(&path).unwrap(), full());
    }

    #[test]
    fn a_minimal_hand_written_file_loads_with_defaults() {
        let text = r#"
format = "patternhaus-instrument"
version = 1
name = "Hit"

[[group]]
id = 0
name = "Main"

[[zone]]
id = 0
group = 0
sample = "samples/hit.wav"
root_key = 60
"#;
        let inst = instrument_from_toml(text).unwrap();
        let z = inst.zone(ZoneId(0)).unwrap();
        assert_eq!(z.keys, KeyRange::ALL);
        assert_eq!(z.velocity, VelRange::ALL);
        assert_eq!(inst.settings, InstrumentSettings::default());
        assert_eq!(inst.group(GroupId(0)).unwrap().amp_env, Envelope::default());
    }

    #[test]
    fn bad_files_are_refused_with_reasons() {
        let ok = instrument_to_toml(&full()).unwrap();
        let cases = [
            (ok.replace("version = 2", "version = 3"), "newer"),
            (ok.replace("version = 2", "version = 0"), "not valid"),
            (
                ok.replace("patternhaus-instrument", "other"),
                "not a Beast Studio",
            ),
            (ok.replace("samples/rel.wav", "../rel.wav"), "relative"),
            (ok.replace("samples/rel.wav", "C:/x.wav"), "relative"),
            (
                ok.replacen("\n\n", "\nsurprise = 1\n\n", 1),
                "unknown field",
            ),
            ("not toml [".to_string(), "instrument.toml"),
            (String::new(), "format"),
        ];
        for (text, why) in cases {
            let err = instrument_from_toml(&text).unwrap_err().to_string();
            assert!(err.contains(why), "{why}: {err}");
        }
        // a registry sample cannot be saved
        let mut inst = full();
        inst.zones.get_mut(&ZoneId(10)).unwrap().sample = SampleRef::Registry(SampleId(1));
        assert!(instrument_to_toml(&inst).is_err());
    }

    /// [`full`] plus the version 2 parts: controls, a script and skin files.
    fn full_v2() -> HausInstrument {
        let mut inst = full();
        let mut c = Control::new("Expression", ControlKind::Knob, 0.0, 1.0);
        c.id = ControlId(5);
        c.value = 0.75;
        c.default = 1.0;
        c.label = "Expr.".into();
        c.cc = Some(11);
        c.display.unit = ControlUnit::Percent;
        c.bindings.push(ControlBinding::new(
            BindingTarget::Group {
                group: GroupId(3),
                param: BindParam::Gain,
            },
            0.0,
            1.0,
        ));
        c.bindings.push(ControlBinding::new(
            BindingTarget::Script {
                variable: "expr".into(),
            },
            0.0,
            127.0,
        ));
        inst.controls.insert(c.id, c);
        let mut m = Control::new("Mic", ControlKind::Menu, 0.0, 1.0);
        m.id = ControlId(6);
        m.display.labels = vec!["Close".into(), "Room".into()];
        inst.controls.insert(m.id, m);
        inst.script = Some(InstrumentScript {
            language: ScriptLanguage::Luau,
            file: "scripts/legato.luau".into(),
            source: "-- legato\nfunction on_note(e) end\n".into(),
            persistent: [
                ("legato_time".to_string(), serde_json::json!(0.25)),
                ("mode".to_string(), serde_json::json!("soft")),
                ("table".to_string(), serde_json::json!([1, 2, 3])),
            ]
            .into(),
        });
        inst.ui = vec!["ui/panel.png".into(), "ui/knobs/big.png".into()];
        let z = inst.zones.get_mut(&ZoneId(21)).unwrap();
        z.trigger = ZoneTrigger::Legato;
        let z = inst.zones.get_mut(&ZoneId(22)).unwrap();
        z.cc_trigger = Some(CcTrigger {
            controller: 64,
            lo: 0.0,
            hi: 0.1,
        });
        inst.modulation.push(ModRoute {
            source: ModSource::Cc { controller: 7 },
            target: ModTarget::Amplitude,
            depth: 1.0,
            curve: ModCurve::Linear,
            group: None,
        });
        inst
    }

    #[test]
    fn version_two_round_trips_controls_scripts_and_skins() {
        let inst = full_v2();
        let text = instrument_to_toml(&inst).unwrap();
        if std::env::var("PH_PRINT_TOML").is_ok() {
            println!("{text}");
        }
        assert!(
            !text.contains("function on_note"),
            "the text lives in scripts/"
        );
        assert!(text.contains("[script]\nlanguage = \"luau\"\nfile = \"scripts/legato.luau\""));
        assert!(text.contains("[[control]]"));
        let mut back = instrument_from_toml(&text).unwrap();
        assert_eq!(back.script.as_ref().unwrap().source, "");
        back.script = inst.script.clone();
        assert_eq!(back, inst);
        assert_eq!(instrument_to_toml(&back).unwrap(), text);

        let dir = tempfile::tempdir().unwrap();
        save_instrument(&inst, dir.path()).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("scripts/legato.luau")).unwrap(),
            "-- legato\nfunction on_note(e) end\n"
        );
        assert_eq!(load_instrument(dir.path()).unwrap(), inst);
        // a missing script file is an error, not a silent empty script
        fs::remove_file(dir.path().join("scripts/legato.luau")).unwrap();
        assert!(load_instrument(dir.path()).is_err());
    }

    /// M3b/T4: the skin is `ui/skin.toml`, listed in `ui`; it loads into the model and the
    /// instrument reopens identically. A broken skin file loads the instrument anyway.
    #[test]
    fn a_skin_saves_to_ui_skin_toml_and_reopens_identically() {
        let mut inst = full_v2();
        let mut skin = Skin::new(400.0, 200.0);
        skin.background = Some(SkinImage::file("ui/panel.png"));
        skin.widgets.push(
            SkinWidget::new(WidgetKind::Knob, 10.0, 10.0, 48.0, 48.0)
                .with_control("Expression")
                .with_image(SkinImage::strip(
                    "ui/knobs/big.png",
                    32,
                    StripOrientation::Vertical,
                )),
        );
        inst.skin = Some(skin);
        let text = instrument_to_toml(&inst).unwrap();
        assert!(
            text.contains("ui = [\"ui/skin.toml\", \"ui/panel.png\", \"ui/knobs/big.png\"]"),
            "{text}"
        );
        let dir = tempfile::tempdir().unwrap();
        save_instrument(&inst, dir.path()).unwrap();
        let written = fs::read_to_string(dir.path().join(SKIN_FILE)).unwrap();
        assert!(written.starts_with("format = \"beast-skin\""), "{written}");
        let (back, warnings) = load_instrument_with_warnings(dir.path()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(back, inst, "reopens identically");
        // a broken skin file: the instrument loads, the file is kept, a warning says why
        fs::write(
            dir.path().join(SKIN_FILE),
            "format = \"beast-skin\"\nversion = 1\nwidth = -1",
        )
        .unwrap();
        let (back, warnings) = load_instrument_with_warnings(dir.path()).unwrap();
        assert_eq!(back.skin, None);
        assert_eq!(back.ui[0], SKIN_FILE, "kept as an opaque ui file");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(!skin_warnings(&back).is_empty());
    }

    #[test]
    fn version_one_files_load_unchanged() {
        // the version 1 text of `full()` (no version 2 parts, so the writer emits only v1 keys)
        let v1 = instrument_to_toml(&full())
            .unwrap()
            .replacen("version = 2", "version = 1", 1);
        assert_eq!(instrument_from_toml(&v1).unwrap(), full());
        // a version 1 file with a version 2 key is refused
        let bad = format!("{v1}\n[script]\nlanguage = \"luau\"\nfile = \"scripts/a.luau\"\n");
        let err = instrument_from_toml(&bad).unwrap_err().to_string();
        assert!(err.contains("version 1 cannot have `script`"), "{err}");
    }

    #[test]
    fn bad_version_two_parts_are_refused() {
        let ok = instrument_to_toml(&full_v2()).unwrap();
        let cases = [
            (ok.replace("scripts/legato.luau", "legato.luau"), "scripts/"),
            (ok.replace("ui/panel.png", "../panel.png"), "under ui/"),
            (
                ok.replace("name = \"Mic\"", "name = \"Expression\""),
                "already used",
            ),
            (
                ok.replace("language = \"luau\"", "language = \"lua\""),
                "unknown variant",
            ),
        ];
        for (text, why) in cases {
            let err = instrument_from_toml(&text).unwrap_err().to_string();
            assert!(err.contains(why), "{why}: {err}");
        }
    }

    /// The example in `docs/formats/haus-instrument.md` loads.
    #[test]
    fn the_documented_example_loads() {
        let doc = include_str!("../../../docs/formats/haus-instrument.md");
        let start = doc.find("```toml\n").expect("example") + 8;
        let end = start + doc[start..].find("```").expect("end of example");
        let inst = instrument_from_toml(&doc[start..end]).unwrap();
        assert_eq!(inst.name, "Felt Piano");
        assert_eq!(inst.zones.len(), 2);
        assert_eq!(inst.group(GroupId(0)).unwrap().amp_env.release, 0.6);
        assert_eq!(
            inst.zone(ZoneId(1))
                .unwrap()
                .looping
                .as_ref()
                .unwrap()
                .crossfade,
            2048
        );
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(300))]

        /// Arbitrary bytes and damaged files never panic the loader.
        #[test]
        fn loader_never_panics(
            bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..400),
            cut in 0usize..2000,
        ) {
            let _ = instrument_from_toml(&String::from_utf8_lossy(&bytes));
            let ok = instrument_to_toml(&full()).unwrap();
            let _ = instrument_from_toml(&ok[..cut.min(ok.len())]);
        }
    }
}
