//! The skin layout file `ui/skin.toml` (M3b/T4), the text form of [`ph_core::Skin`].
//! Every key is documented in `docs/formats/haus-skin.md`.
//!
//! The file is versioned on its own (`format = "beast-skin"`, `version = 1`). A file of a
//! later version still loads, with a warning: keys this build does not know are kept in the
//! model's `extra` maps and written back, and widget kinds it does not know are kept but not
//! drawn. Reading never panics on any input.

use crate::{FormatError, FormatResult};
use ph_core::{SKIN_FILE_VERSION, SKIN_FORMAT_NAME, Skin};
use serde::Serialize;

fn invalid(m: impl Into<String>) -> FormatError {
    FormatError::Invalid(m.into())
}

/// Parses `ui/skin.toml` text: the skin and the warnings it raised (a later version).
/// Fails on text that is not TOML, a wrong or missing `format`, a version below 1, or a
/// skin that breaks [`ph_core::validate_skin`].
pub fn skin_from_toml(text: &str) -> FormatResult<(Skin, Vec<String>)> {
    let mut table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| invalid(format!("skin.toml: {}", e.message())))?;
    match table.remove("format") {
        Some(toml::Value::String(f)) if f == SKIN_FORMAT_NAME => {}
        Some(other) => {
            return Err(invalid(format!(
                "skin.toml: format is {other}, not \"{SKIN_FORMAT_NAME}\""
            )));
        }
        None => return Err(invalid("skin.toml has no `format` key")),
    }
    let version = match table.remove("version") {
        Some(toml::Value::Integer(v)) if v >= 1 => v,
        _ => return Err(invalid("skin.toml needs `version`, 1 or more")),
    };
    let mut warnings = Vec::new();
    if version > SKIN_FILE_VERSION as i64 {
        warnings.push(format!(
            "skin.toml is version {version}, newer than this build ({SKIN_FILE_VERSION}): parts of the panel may not show"
        ));
    }
    let skin: Skin = toml::Value::Table(table)
        .try_into()
        .map_err(|e: toml::de::Error| invalid(format!("skin.toml: {}", e.message())))?;
    ph_core::validate_skin(&skin)?;
    Ok((skin, warnings))
}

#[derive(Serialize)]
struct SkinFile<'a> {
    format: &'static str,
    version: u32,
    #[serde(flatten)]
    skin: &'a Skin,
}

/// The exact text `ui/skin.toml` holds for `skin`; the same skin always gives the same
/// bytes.
pub fn skin_to_toml(skin: &Skin) -> FormatResult<String> {
    ph_core::validate_skin(skin)?;
    toml::to_string(&SkinFile {
        format: SKIN_FORMAT_NAME,
        version: SKIN_FILE_VERSION,
        skin,
    })
    .map_err(|e| invalid(format!("skin.toml: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ph_core::*;

    pub(crate) fn sample() -> Skin {
        let mut s = Skin::new(640.0, 360.0);
        s.background_color = Some(SkinColor::rgb(0x102030));
        s.background = Some(SkinImage::file("ui/bg.png"));
        s.widgets.push(
            SkinWidget::new(WidgetKind::Knob, 20.0, 40.0, 64.0, 64.0)
                .with_control("Cutoff")
                .with_image(SkinImage::strip(
                    "ui/knob.png",
                    64,
                    StripOrientation::Horizontal,
                )),
        );
        let mut l = SkinWidget::new(WidgetKind::Label, 20.0, 110.0, 64.0, 16.0);
        l.text = Some("Cutoff".into());
        l.text_size = Some(11.0);
        l.text_color = Some(SkinColor(0x80ff_ffff));
        l.align = Some(TextAlign::Left);
        s.widgets.push(l);
        let mut k = SkinWidget::new(WidgetKind::Keyboard, 0.0, 300.0, 640.0, 60.0);
        k.keys = Some([24, 96]);
        k.colors.push(KeyColor {
            lo: 36,
            hi: 60,
            color: SkinColor::rgb(0x33aaff),
        });
        k.keyswitch_color = Some(SkinColor::rgb(0xff3366));
        s.widgets.push(k);
        s.widgets.push(
            SkinWidget::new(WidgetKind::Button, 100.0, 40.0, 64.0, 32.0)
                .with_control("Hold")
                .with_image(SkinImage::builtin(BuiltinImage::Button)),
        );
        s
    }

    #[test]
    fn a_skin_round_trips_to_the_same_bytes() {
        let s = sample();
        let text = skin_to_toml(&s).unwrap();
        assert!(
            text.starts_with("format = \"beast-skin\"\nversion = 1\n"),
            "{text}"
        );
        assert!(text.contains("[[widget]]"), "{text}");
        assert!(text.contains("#80ffffff"), "{text}");
        let (back, w) = skin_from_toml(&text).unwrap();
        assert!(w.is_empty());
        assert_eq!(back, s);
        assert_eq!(skin_to_toml(&back).unwrap(), text);
    }

    #[test]
    fn unknown_keys_and_kinds_from_a_later_version_are_kept() {
        let text = "format = \"beast-skin\"\nversion = 3\nwidth = 100\nheight = 50\ntheme_hint = \"dark\"\n\n[[widget]]\nkind = \"xy_pad\"\nx = 1\ny = 2\nwidth = 10\nheight = 10\nspring = 0.5\n\n[[widget]]\nkind = \"knob\"\nx = 0\ny = 0\nwidth = 8\nheight = 8\ncontrol = \"A\"\n[widget.image]\nfile = \"ui/k.png\"\nframes = 4\nshadow = true\n";
        let (s, w) = skin_from_toml(text).unwrap();
        assert_eq!(w.len(), 1, "a newer version warns: {w:?}");
        assert_eq!(s.extra["theme_hint"], serde_json::json!("dark"));
        assert_eq!(s.widgets[0].kind, WidgetKind::Other("xy_pad".into()));
        assert_eq!(s.widgets[0].extra["spring"], serde_json::json!(0.5));
        assert_eq!(
            s.widgets[1].image.as_ref().unwrap().extra["shadow"],
            serde_json::json!(true)
        );
        let again = skin_to_toml(&s).unwrap();
        let (back, _) = skin_from_toml(&again).unwrap();
        assert_eq!(back, s, "kept through a write");
        assert!(again.contains("kind = \"xy_pad\""), "{again}");
        assert!(again.contains("spring = 0.5"), "{again}");
    }

    #[test]
    fn bad_files_are_refused_never_panic() {
        for bad in [
            "",
            "not toml [",
            "format = \"other\"\nversion = 1\nwidth = 1\nheight = 1",
            "format = \"beast-skin\"\nwidth = 1\nheight = 1",
            "format = \"beast-skin\"\nversion = 0\nwidth = 1\nheight = 1",
            "format = \"beast-skin\"\nversion = 1\nwidth = 0\nheight = 1",
            "format = \"beast-skin\"\nversion = 1\nwidth = 10\nheight = 10\nbackground = { file = \"../x.png\" }",
            "format = \"beast-skin\"\nversion = 1\nwidth = 10\nheight = 10\nbackground = { file = \"C:/x.png\" }",
            "format = \"beast-skin\"\nversion = 1\nwidth = 10\nheight = 10\nbackground = { file = \"images/x.png\" }",
            "format = \"beast-skin\"\nversion = 1\nwidth = 10\nheight = 10\nbackground_color = \"red\"",
            "format = \"beast-skin\"\nversion = 1\nwidth = 10\nheight = 10\n[[widget]]\nkind = \"knob\"\nx = 0\ny = 0\nwidth = 1\nheight = 1\nimage = { file = \"ui/a.png\", frames = 0 }",
        ] {
            assert!(skin_from_toml(bad).is_err(), "refused: {bad}");
        }
    }
}
