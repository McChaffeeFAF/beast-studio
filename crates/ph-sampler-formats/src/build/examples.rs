//! Four native example instruments with Luau scripts: legato with glide, humanize (seeded
//! timing and velocity) and strum (M3b/T3), and legato harmony (M3b/T6: legato with glide,
//! humanize and a generated diatonic third, the script of M3b acceptance criterion 1). Everything is generated here: the sample
//! is a synthesised tone, the scripts are ours (`examples/*.luau`). They are test fixtures and
//! factory examples: `write_example` writes an instrument folder `sampler.load` reads.

use ph_core::*;
use std::path::{Path, PathBuf};

/// An example instrument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Example {
    /// One note at a time; a key over a held key glides from its pitch.
    Legato,
    /// Seeded late starts and velocity spread.
    Humanize,
    /// A major chord strummed upwards from every key.
    Strum,
    /// Legato with glide, humanize, and a diatonic third above every note (C major).
    LegatoHarmony,
}

impl Example {
    pub const ALL: [Example; 4] = [
        Example::Legato,
        Example::Humanize,
        Example::Strum,
        Example::LegatoHarmony,
    ];

    /// The instrument's name (and the folder name `write_example` uses).
    pub fn name(self) -> &'static str {
        match self {
            Example::Legato => "Legato Glide",
            Example::Humanize => "Humanize",
            Example::Strum => "Strum",
            Example::LegatoHarmony => "Legato Harmony",
        }
    }

    /// The Luau script.
    pub fn script(self) -> &'static str {
        match self {
            Example::Legato => include_str!("examples/legato.luau"),
            Example::Humanize => include_str!("examples/humanize.luau"),
            Example::Strum => include_str!("examples/strum.luau"),
            Example::LegatoHarmony => include_str!("examples/legato_harmony.luau"),
        }
    }
}

/// The example's sample: a 2-second tone at C4 (261.63 Hz) with a few harmonics, 48 kHz
/// mono, whose loop is a whole number of cycles near its end (so held notes sustain).
pub fn example_tone() -> (Vec<f32>, u64, u64) {
    const RATE: f64 = 48_000.0;
    const HZ: f64 = 261.625_565_300_598_6;
    let frames = 2 * RATE as usize;
    let x = (0..frames)
        .map(|i| {
            let t = i as f64 / RATE;
            let p = std::f64::consts::TAU * HZ * t;
            (0.3 * p.sin() + 0.12 * (2.0 * p).sin() + 0.05 * (3.0 * p).sin()) as f32
        })
        .collect();
    // 100 cycles ending about 0.1 s before the end
    let period = RATE / HZ;
    let end = (frames as f64 - 0.1 * RATE).round() as u64;
    let start = (end as f64 - 100.0 * period).round() as u64;
    (x, start, end)
}

/// The example as a model instrument (its zone's sample is `samples/tone.wav`).
pub fn example_instrument(example: Example) -> HausInstrument {
    let mut inst = HausInstrument::new(example.name());
    let mut g = Group::new("Tone");
    g.amp_env.attack = 0.002;
    g.amp_env.release = 0.12;
    inst.groups.insert(g.id, g);
    let (_, start, end) = example_tone();
    let mut z = Zone::new(
        GroupId(0),
        SampleRef::File("samples/tone.wav".into()),
        KeyRange::ALL,
        60,
    );
    z.looping = Some(ZoneLoop {
        mode: LoopMode::Forward,
        start,
        end,
        crossfade: 0,
        on_release: LoopRelease::Continue,
    });
    inst.zones.insert(z.id, z);
    inst.script = Some(InstrumentScript::new(
        ScriptLanguage::Luau,
        example.script(),
    ));
    inst
}

/// Writes the example into `dir/<name>/` (instrument.toml, samples/tone.wav and
/// scripts/main.luau) and returns the folder.
pub fn write_example(example: Example, dir: &Path) -> std::io::Result<PathBuf> {
    let folder = dir.join(example.name());
    let inst = example_instrument(example);
    ph_formats::instrument::save_instrument(&inst, &folder)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    let (tone, _, _) = example_tone();
    ph_formats::encode::write_wav(
        &folder.join("samples/tone.wav"),
        &[tone],
        48_000,
        ph_formats::encode::WavFormat::Float32,
    )
    .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(folder)
}
