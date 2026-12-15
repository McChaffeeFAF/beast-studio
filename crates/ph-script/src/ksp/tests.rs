//! Unit tests of the KSP engine. The fixtures are in `tests/ksp_fixtures.rs`, the fuzzer in
//! `tests/ksp_fuzz.rs`.

use super::*;

#[test]
fn a_compile_error_names_its_line() {
    let e = compile::compile("on init\n  declare $x\n  $x := \nend on\n").unwrap_err();
    assert_eq!(e.line, 3, "{e}");
    assert!(e.to_string().starts_with("line 3: "), "{e}");
}

#[test]
fn declared_widgets_lists_the_widgets_in_order() {
    let src = "on init\n  declare ui_knob $Tone (0, 100, 1)\n  declare $plain\n  declare ui_button $Go\nend on\n";
    let w = declared_widgets(src, &InstrumentInfo::default()).unwrap();
    let names: Vec<&str> = w.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["Tone", "Go"]);
    assert_eq!((w[0].min, w[0].max), (0, 100));
    assert!(declared_widgets("on init\n  $x := 1\nend on\n", &InstrumentInfo::default()).is_err());
}
