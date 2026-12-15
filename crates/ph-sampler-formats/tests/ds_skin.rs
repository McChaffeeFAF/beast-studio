//! F-DS-16 (M3b/T4): a DecentSampler `<ui>` drawn from its own images. The generated preset
//! (`build::skins::DS_SKIN_PRESET`, code-generated images) has a KnobMan knob strip, a
//! slider without a custom skin, a label, a menu, an image button, a rectangle and keyboard
//! colours. The import builds a skin whose widgets name the controls T2 made, lists the
//! images to copy into `ui/`, colours the keyboard and reports what it does not draw.

use ph_core::*;
use ph_sampler_formats::build::skins::write_ds_skin;
use ph_sampler_formats::{DecentSampler, ImportInput, Importer, SampleSource};

#[test]
fn f_ds_16_the_ui_becomes_a_skin_with_its_images() {
    let dir = tempfile::tempdir().unwrap();
    let preset = write_ds_skin(dir.path()).unwrap();
    let imp = DecentSampler.import(ImportInput::Path(&preset)).unwrap();
    let inst = &imp.instrument;
    let skin = inst.skin.as_ref().expect("a skin");
    assert_eq!(
        (skin.width, skin.height),
        (480.0, 300.0),
        "the panel plus the keyboard"
    );
    assert_eq!(skin.background_color, Some(SkinColor(0xff20_3040)));
    assert_eq!(
        skin.background.as_ref().unwrap().file.as_deref(),
        Some("ui/images/bg.png")
    );
    // the knob: its strip, bound to the control T2 made
    let knob = &skin.widgets[0];
    assert_eq!(knob.kind, WidgetKind::Knob);
    assert_eq!(knob.control.as_deref(), Some("Volume"));
    let img = knob.image.as_ref().unwrap();
    assert_eq!(
        (img.file.as_deref(), img.frames, img.orientation),
        (Some("ui/images/knob.png"), 32, StripOrientation::Horizontal)
    );
    assert_eq!((knob.x, knob.y, knob.width), (20.0, 20.0, 90.0));
    // the labeled knob's label, under it
    let label = &skin.widgets[1];
    assert_eq!(label.kind, WidgetKind::Label);
    assert_eq!(label.text.as_deref(), Some("Volume"));
    assert_eq!(label.text_color, Some(SkinColor(0xffff_e0b0)));
    assert_eq!(label.y + label.height, 130.0);
    // the slider without a custom skin: the app's own, still bound
    let slider = &skin.widgets[2];
    assert_eq!(
        (slider.kind.clone(), slider.control.as_deref()),
        (WidgetKind::Slider, Some("Attack"))
    );
    assert!(slider.image.is_none());
    let text = &skin.widgets[3];
    assert_eq!(text.text.as_deref(), Some("Skinned Keys"));
    assert_eq!(text.align, Some(TextAlign::Left));
    let menu = &skin.widgets[4];
    assert_eq!(menu.kind, WidgetKind::Menu);
    assert_eq!(menu.background_color, Some(SkinColor(0xff2a_3440)));
    let mc = inst
        .control_named(menu.control.as_deref().unwrap())
        .unwrap();
    assert_eq!(mc.display.labels, ["Close", "Room", "Hall"]);
    let button = &skin.widgets[5];
    assert_eq!(button.kind, WidgetKind::Switch);
    assert_eq!(
        button
            .states
            .iter()
            .map(|s| s.file.clone().unwrap())
            .collect::<Vec<_>>(),
        ["ui/images/off.png", "ui/images/on.png"]
    );
    // the keyboard under the panel, DecentSampler's colours at a quarter of their alpha
    let kb = skin.widgets.last().unwrap();
    assert_eq!(kb.kind, WidgetKind::Keyboard);
    assert_eq!((kb.y, kb.height), (220.0, 80.0));
    assert_eq!(
        kb.colors,
        [
            KeyColor {
                lo: 36,
                hi: 47,
                color: SkinColor(0x3f33_aaff)
            },
            KeyColor {
                lo: 48,
                hi: 72,
                color: SkinColor(0x3fff_8a3d)
            },
        ]
    );
    // every control widget names a real control; the files are listed and found
    assert!(skin_warnings(inst).is_empty(), "{:?}", skin_warnings(inst));
    assert_eq!(
        inst.ui,
        [
            "ui/images/bg.png",
            "ui/images/knob.png",
            "ui/images/off.png",
            "ui/images/on.png"
        ]
    );
    for f in &imp.ui {
        let SampleSource::File(p) = &f.source else {
            panic!("a file")
        };
        assert!(p.is_file(), "{}", p.display());
    }
    assert_eq!(imp.ui.len(), 4);
    // what is not drawn is in the report
    let whats: Vec<&str> = imp.report.notes.iter().map(|n| n.what.as_str()).collect();
    assert!(whats.contains(&"ui:skin:rectangle"), "{whats:?}");
    assert!(whats.contains(&"ui:skin:control.style"), "{whats:?}");
    validate_skin(skin).unwrap();
}

#[test]
fn images_outside_the_preset_folder_are_refused_and_reported() {
    let dir = tempfile::tempdir().unwrap();
    let preset = write_ds_skin(dir.path()).unwrap();
    let text = std::fs::read_to_string(&preset)
        .unwrap()
        .replace("images/bg.png", "../../secret.png")
        .replace("images/knob.png", "C:/Windows/knob.png")
        .replace("images/off.png", "images/none.png");
    std::fs::write(&preset, text).unwrap();
    let imp = DecentSampler.import(ImportInput::Path(&preset)).unwrap();
    let skin = imp.instrument.skin.as_ref().unwrap();
    assert!(skin.background.is_none());
    assert!(skin.widgets[0].image.is_none(), "the knob falls back");
    assert!(
        skin.widgets[5].states.is_empty(),
        "a missing state image drops the set"
    );
    assert!(imp.ui.iter().all(|f| f.name.starts_with("ui/images/")));
    let skipped: Vec<&str> = imp
        .report
        .notes
        .iter()
        .filter(|n| n.kind == ImportNoteKind::Skipped)
        .map(|n| n.detail.as_str())
        .collect();
    assert!(
        skipped
            .iter()
            .any(|d| d.contains("outside the preset's folder")),
        "{skipped:?}"
    );
    assert!(skipped.iter().any(|d| d.contains("missing")), "{skipped:?}");
}
