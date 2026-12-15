//! Generated skin fixtures (M3b/T4): images drawn by code (integer arithmetic and square
//! roots only, so they are the same bytes everywhere), a native instrument with a skin, and
//! a DecentSampler preset whose `<ui>` uses image strips, state images, a label, a menu and
//! keyboard colours. Nothing here comes from a real library.

use ph_core::*;
use ph_formats::png::encode_rgba;
use std::path::{Path, PathBuf};

fn px(buf: &mut [u8], w: u32, x: u32, y: u32, c: [u8; 4]) {
    let i = ((y * w + x) * 4) as usize;
    buf[i..i + 4].copy_from_slice(&c);
}

/// A dark panel background: a vertical gradient with faint diagonal stripes and a border.
pub fn background_png(w: u32, h: u32) -> Vec<u8> {
    let mut b = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let g = (y * 40 / h) as u8;
            let stripe = (x + y) % 24 < 2;
            let edge = x < 3 || y < 3 || x >= w - 3 || y >= h - 3;
            let c = if edge {
                [0x6a, 0x7a, 0x8c, 255]
            } else if stripe {
                [0x24 + g, 0x2e + g, 0x3a + g, 255]
            } else {
                [0x16 + g, 0x1e + g, 0x28 + g, 255]
            };
            px(&mut b, w, x, y, c);
        }
    }
    encode_rgba(w, h, &b)
}

/// A knob strip of `frames` frames of `size × size`: a disk with a rim whose inside fills
/// from the bottom up to the frame's value (frame 0 empty, the last full); transparent
/// outside the disk.
pub fn knob_strip_png(frames: u32, size: u32, horizontal: bool) -> Vec<u8> {
    let (w, h) = if horizontal {
        (frames * size, size)
    } else {
        (size, frames * size)
    };
    let mut b = vec![0u8; (w * h * 4) as usize];
    let r = size as f32 * 0.46;
    for f in 0..frames {
        let level = size as f32 * (0.08 + 0.84 * f as f32 / (frames - 1).max(1) as f32);
        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 + 0.5 - size as f32 / 2.0;
                let dy = y as f32 + 0.5 - size as f32 / 2.0;
                let d = (dx * dx + dy * dy).sqrt();
                let c = if d > r {
                    continue;
                } else if d > r - size as f32 * 0.07 {
                    [0xc8, 0xd0, 0xd8, 255]
                } else if (size - y) as f32 <= level {
                    [0xff, 0x8a, 0x3d, 255]
                } else {
                    [0x2a, 0x2f, 0x36, 255]
                };
                let (fx, fy) = if horizontal {
                    (f * size + x, y)
                } else {
                    (x, f * size + y)
                };
                px(&mut b, w, fx, fy, c);
            }
        }
    }
    encode_rgba(w, h, &b)
}

/// A button image: a box with a border, lit (`on`) or dark.
pub fn button_png(w: u32, h: u32, on: bool) -> Vec<u8> {
    let mut b = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let edge = x < 2 || y < 2 || x >= w - 2 || y >= h - 2;
            let c = match (edge, on) {
                (true, true) => [0xff, 0xe0, 0x66, 255],
                (true, false) => [0x55, 0x5c, 0x66, 255],
                (false, true) => [0xd9, 0x9a, 0x1a, 255],
                (false, false) => [0x24, 0x28, 0x2e, 255],
            };
            px(&mut b, w, x, y, c);
        }
    }
    encode_rgba(w, h, &b)
}

fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(path, bytes)
}

fn tone(path: &Path) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let x = super::tagged_tone(1, 261.63, 48_000, 48_000);
    ph_formats::encode::write_wav(path, &[x], 48_000, ph_formats::encode::WavFormat::Float32)
        .map_err(|e| std::io::Error::other(e.to_string()))
}

/// The native skin fixture as a model: controls Cutoff (knob, group gain), Air (slider),
/// Mode (menu Soft/Mid/Hard), Hold (switch), two keyswitched articulations (C1 sustain, C#1
/// staccato) and a 480 × 270 skin using `ui/bg.png`, `ui/knob.png` (32 frames, horizontal),
/// a built-in slider, `ui/off.png`/`ui/on.png` and a keyboard with a colour range.
pub fn native_skin_instrument() -> HausInstrument {
    let mut inst = HausInstrument::new("Skinned Pad");
    let mut g = Group::new("Sustain");
    g.articulations = vec![ArticulationId(0)];
    inst.groups.insert(g.id, g);
    let mut g2 = Group::new("Staccato");
    g2.id = GroupId(1);
    g2.articulations = vec![ArticulationId(1)];
    g2.amp_env.release = 0.05;
    inst.groups.insert(g2.id, g2);
    for (i, (name, key)) in [("sustain", 24u8), ("staccato", 25)].iter().enumerate() {
        inst.articulations.push(Articulation {
            id: ArticulationId(i as u32),
            name: name.to_string(),
            trigger: ArticulationTrigger::Key { key: *key },
            color: None,
        });
    }
    for (i, g) in [GroupId(0), GroupId(1)].iter().enumerate() {
        let mut z = Zone::new(
            *g,
            SampleRef::File("samples/tone.wav".into()),
            KeyRange { lo: 48, hi: 72 },
            60,
        );
        z.id = ZoneId(i as u32);
        inst.zones.insert(z.id, z);
    }
    let mut controls = vec![
        Control::new("Cutoff", ControlKind::Knob, 0.0, 1.0),
        Control::new("Air", ControlKind::Slider, 0.0, 1.0),
        Control::new("Mode", ControlKind::Menu, 0.0, 2.0),
        Control::new("Hold", ControlKind::Switch, 0.0, 1.0),
    ];
    controls[0].value = 0.75;
    controls[0].default = 0.5;
    controls[0].bindings.push(ControlBinding::new(
        BindingTarget::Group {
            group: GroupId(0),
            param: BindParam::Gain,
        },
        0.0,
        1.0,
    ));
    controls[1].value = 0.25;
    controls[2].display.labels = vec!["Soft".into(), "Mid".into(), "Hard".into()];
    controls[2].display.steps = Some(3);
    controls[2].value = 1.0;
    controls[3].value = 1.0;
    for (i, mut c) in controls.into_iter().enumerate() {
        c.id = ControlId(i as u32);
        inst.controls.insert(c.id, c);
    }
    let mut s = Skin::new(480.0, 270.0);
    s.background_color = Some(SkinColor::rgb(0x101820));
    s.background = Some(SkinImage::file("ui/bg.png"));
    s.widgets.push(
        SkinWidget::new(WidgetKind::Knob, 24.0, 24.0, 96.0, 96.0)
            .with_control("Cutoff")
            .with_image(SkinImage::strip(
                "ui/knob.png",
                32,
                StripOrientation::Horizontal,
            )),
    );
    let mut l = SkinWidget::new(WidgetKind::Label, 24.0, 124.0, 96.0, 18.0);
    l.text = Some("Cutoff".into());
    l.text_size = Some(14.0);
    l.text_color = Some(SkinColor::rgb(0xffd8a8));
    s.widgets.push(l);
    s.widgets.push(
        SkinWidget::new(WidgetKind::Slider, 150.0, 20.0, 32.0, 128.0)
            .with_control("Air")
            .with_image(SkinImage::builtin(BuiltinImage::Slider)),
    );
    let mut m = SkinWidget::new(WidgetKind::Menu, 210.0, 30.0, 120.0, 26.0).with_control("Mode");
    m.background_color = Some(SkinColor::rgb(0x202a36));
    m.text_color = Some(SkinColor::rgb(0xffffff));
    m.text_size = Some(16.0);
    m.align = Some(TextAlign::Left);
    s.widgets.push(m);
    let mut sw = SkinWidget::new(WidgetKind::Switch, 360.0, 30.0, 80.0, 32.0).with_control("Hold");
    sw.states = vec![SkinImage::file("ui/off.png"), SkinImage::file("ui/on.png")];
    s.widgets.push(sw);
    let mut v = SkinWidget::new(WidgetKind::Label, 210.0, 70.0, 120.0, 18.0).with_control("Mode");
    v.text_color = Some(SkinColor(0xc0ff_ffff));
    s.widgets.push(v);
    let mut k = SkinWidget::new(WidgetKind::Keyboard, 0.0, 190.0, 480.0, 80.0);
    k.colors.push(KeyColor {
        lo: 60,
        hi: 64,
        color: SkinColor(0x6033_aaff),
    });
    s.widgets.push(k);
    inst.skin = Some(s);
    inst.ui = vec![
        "ui/bg.png".into(),
        "ui/knob.png".into(),
        "ui/off.png".into(),
        "ui/on.png".into(),
    ];
    inst
}

/// Writes the native skin fixture into `dir/Skinned Pad/` (instrument.toml, ui/skin.toml,
/// its images, samples/tone.wav) and returns the folder.
pub fn write_native_skin(dir: &Path) -> std::io::Result<PathBuf> {
    let folder = dir.join("Skinned Pad");
    let inst = native_skin_instrument();
    ph_formats::instrument::save_instrument(&inst, &folder)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    write(&folder.join("ui/bg.png"), &background_png(480, 270))?;
    write(&folder.join("ui/knob.png"), &knob_strip_png(32, 48, true))?;
    write(&folder.join("ui/off.png"), &button_png(80, 32, false))?;
    write(&folder.join("ui/on.png"), &button_png(80, 32, true))?;
    tone(&folder.join("samples/tone.wav"))?;
    Ok(folder)
}

/// The DecentSampler skin fixture's preset text (F-DS-16).
pub const DS_SKIN_PRESET: &str = r#"<DecentSampler minVersion="1.6.0">
  <ui width="480" height="220" bgColor="FF203040" bgImage="images/bg.png">
    <tab name="main">
      <labeled-knob x="20" y="20" width="90" height="110" label="Volume" textColor="FFFFE0B0" textSize="14"
          style="custom_skin_vertical_drag" customSkinImage="images/knob.png" customSkinNumFrames="32"
          customSkinImageOrientation="horizontal" minValue="0" maxValue="1" value="0.7">
        <binding type="amp" level="instrument" position="0" parameter="AMP_VOLUME" translationOutputMin="0" translationOutputMax="1"/>
      </labeled-knob>
      <control x="130" y="20" width="30" height="110" parameterName="Attack" style="linear_vertical" minValue="0" maxValue="1" value="0.2">
        <binding type="amp" level="instrument" position="0" parameter="ENV_ATTACK" translationOutputMin="0" translationOutputMax="2"/>
      </control>
      <label x="190" y="20" width="160" height="20" text="Skinned Keys" textColor="FFFFFFFF" textSize="16" hAlign="left"/>
      <menu x="190" y="50" width="120" height="24" textColor="FFFFFFFF" backgroundColor="FF2A3440" value="2">
        <option name="Close"/>
        <option name="Room"/>
        <option name="Hall"/>
      </menu>
      <button x="330" y="50" width="80" height="32" style="image" value="0">
        <state name="Off" mainImage="images/off.png"/>
        <state name="On" mainImage="images/on.png"/>
      </button>
      <rectangle x="190" y="100" width="200" height="4" fillColor="FF808080"/>
    </tab>
    <keyboard>
      <color loNote="36" hiNote="47" color="FF33AAFF"/>
      <color loNote="48" hiNote="72" color="FFFF8A3D"/>
    </keyboard>
  </ui>
  <groups>
    <group name="Keys">
      <sample path="samples/c4.wav" rootNote="60" loNote="36" hiNote="72"/>
    </group>
  </groups>
</DecentSampler>
"#;

/// Writes the DecentSampler skin fixture into `dir/Skinned Keys/` (the preset, its images
/// under `images/`, `samples/c4.wav`) and returns the preset's path.
pub fn write_ds_skin(dir: &Path) -> std::io::Result<PathBuf> {
    let folder = dir.join("Skinned Keys");
    write(&folder.join("images/bg.png"), &background_png(480, 220))?;
    write(
        &folder.join("images/knob.png"),
        &knob_strip_png(32, 64, true),
    )?;
    write(&folder.join("images/off.png"), &button_png(80, 32, false))?;
    write(&folder.join("images/on.png"), &button_png(80, 32, true))?;
    tone(&folder.join("samples/c4.wav"))?;
    let preset = folder.join("Skinned Keys.dspreset");
    write(&preset, DS_SKIN_PRESET.as_bytes())?;
    Ok(preset)
}
