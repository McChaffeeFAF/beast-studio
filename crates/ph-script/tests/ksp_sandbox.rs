//! M3b criterion 3 for KSP (M3b/T7): a KSP script cannot reach files, the OS, the network or
//! another instrument, and each try is a plain error. The Luau half is in
//! `src/luau/tests.rs` (`files_the_os_the_network_and_modules_are_not_there`,
//! `instruments_cannot_reach_each_other`).
//!
//! - **Files:** KSP's file functions (ch. 15 of the reference) compile, so a library that
//!   uses them still loads, but each one is logged as unsupported with its line when reached
//!   and does nothing: the file named is untouched and nothing is written.
//! - **The OS and the network:** KSP has no such commands. A name the parity table does not
//!   know is a compile error naming its line ("unknown command"), so the script does not run.
//! - **Other instruments:** each instrument's script is its own instance with its own
//!   variables and persistent values, and it sees only its own groups.

use ph_script::host::Input;
use ph_script::ksp::KspEngine;
use ph_script::*;

const SR: f64 = 48_000.0;

fn group(id: u32, name: &str) -> GroupInfo {
    GroupInfo {
        id,
        name: name.into(),
        volume_db: 0.0,
        filter: None,
        attack: 0.0,
        release: 0.0,
        modulators: Vec::new(),
    }
}

fn info(groups: &[&str]) -> InstrumentInfo {
    InstrumentInfo {
        groups: groups
            .iter()
            .enumerate()
            .map(|(i, g)| group(i as u32, g))
            .collect(),
        zones: vec![ZoneInfo {
            id: 0,
            group: 0,
            keys: (0, 127),
            velocity: (1, 127),
            volume_db: 0.0,
            pan: 0.0,
        }],
        ..InstrumentInfo::default()
    }
}

fn host(src: &str, info: &InstrumentInfo) -> ScriptHost {
    let engine = KspEngine::new(src).unwrap_or_else(|e| panic!("does not compile: {e}"));
    let cfg = HostConfig {
        sample_rate: SR,
        seed: script_seed(7),
        budget: Budget::default(),
    };
    ScriptHost::with_instrument(Box::new(engine), cfg, Some(info))
}

/// Plays one note at 0 (released at 4800) and runs to 0.5 s; returns the log as
/// `"<level> L<line> <message>"`.
fn play(h: &mut ScriptHost) -> Vec<String> {
    let mut out = Vec::new();
    for (time, item) in [
        (
            0,
            ScriptEvent::NoteOn {
                id: 1,
                key: 60,
                velocity: 0.8,
                pan: 0.0,
                tune: 0.0,
            },
        ),
        (
            4800,
            ScriptEvent::NoteOff {
                id: 1,
                key: 60,
                velocity: 0.0,
            },
        ),
    ] {
        h.input(Input::Event(Stamped { time, item }), &mut out);
    }
    h.input(Input::Horizon(24_000), &mut out);
    h.take_log()
        .iter()
        .map(|l| {
            let lv = match l.level {
                LogLevel::Info => "info",
                LogLevel::Warning => "warn",
                LogLevel::Error => "error",
            };
            match l.line {
                Some(n) => format!("{lv} L{n} {}", l.message),
                None => format!("{lv} {}", l.message),
            }
        })
        .collect()
}

/// A folder with one file, to show nothing touched it (removed on drop).
struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn folder() -> (Folder, String) {
    let dir = std::env::temp_dir().join(format!("ph-ksp-sandbox-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("secret.nka"), "secret").unwrap();
    let path = dir.join("secret.nka").to_string_lossy().replace('\\', "/");
    (Folder(dir), path)
}

fn listing(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn ksp_file_functions_are_logged_with_their_line_and_touch_nothing() {
    let (dir, path) = folder();
    let src = format!(
        "on init
    declare %data[4] := (1, 2, 3, 4)
    declare !names[2]
    declare @where
    message(\"before\")
end on
on note
    load_array(%data, 0)
    save_array(%data, 0)
    load_array_str(%data, \"{path}\")
    save_array_str(%data, \"{path}\")
    load_midi_file(\"{path}\")
    save_midi_file(\"{path}\")
    @where := get_folder($GET_FOLDER_LIBRARY_DIR)
    message(\"after \" & %data[0])
end on
"
    );
    let mut h = host(&src, &info(&["main"]));
    let log = play(&mut h);
    for (name, line) in [
        ("load_array", 8),
        ("save_array", 9),
        ("load_array_str", 10),
        ("save_array_str", 11),
        ("load_midi_file", 12),
        ("save_midi_file", 13),
        ("get_folder", 14),
    ] {
        let want = format!("warn L{line} unsupported: {name} (line {line})");
        assert!(log.contains(&want), "no {want:?} in {log:#?}");
    }
    assert!(log.contains(&"info L15 after 1".to_string()), "{log:#?}");
    assert!(h.running(), "the script carries on: {log:#?}");
    assert_eq!(
        std::fs::read_to_string(dir.0.as_path().join("secret.nka")).unwrap(),
        "secret",
        "the file is untouched"
    );
    assert_eq!(
        listing(dir.0.as_path()),
        ["secret.nka"],
        "nothing was written"
    );
}

#[test]
fn ksp_has_no_way_to_the_os_or_the_network() {
    for (call, name) in [
        ("system(\"echo hi\")", "system"),
        ("os_execute(\"echo hi\")", "os_execute"),
        ("shell(\"rm -rf /\")", "shell"),
        ("http_get(\"http://example.com\")", "http_get"),
        ("open_url(\"http://example.com\")", "open_url"),
        ("socket_connect(\"example.com\", 80)", "socket_connect"),
        ("getenv(\"PATH\")", "getenv"),
        ("load_script(\"other.txt\")", "load_script"),
    ] {
        let src = format!("on init\n    declare $x\n    {call}\nend on\n");
        let e = match KspEngine::new(&src) {
            Ok(_) => panic!("{call} compiled"),
            Err(e) => e,
        };
        assert_eq!(e.line, 3, "{call}: {e}");
        assert!(
            e.to_string().contains(&format!("unknown command {name}")),
            "{call}: {e}"
        );
    }
}

#[test]
fn ksp_instruments_cannot_reach_each_other() {
    // instrument A: a variable and a persistent value of its own, and two groups
    let a_src = "on init
    declare $shared := 42
    declare $keep := 7
    make_persistent($keep)
    message(\"a \" & $shared & \" \" & get_group_idx(\"body\"))
end on
";
    // instrument B: the same names, and A's group asked for by name and by index
    let b_src = "on init
    declare $shared
    declare $keep
    make_persistent($keep)
    message(\"b \" & $shared & \" \" & $keep & \" \" & get_group_idx(\"body\") & \" \" & $NUM_GROUPS)
end on
on note
    disallow_group($ALL_GROUPS)
    allow_group(1)
end on
";
    let mut a = host(a_src, &info(&["main", "body"]));
    let mut b = host(b_src, &info(&["main"]));
    let la = play(&mut a);
    let lb = play(&mut b);
    assert!(la.contains(&"info L5 a 42 1".to_string()), "{la:#?}");
    assert!(
        lb.contains(&"info L5 b 0 0 -1 1".to_string()),
        "B sees none of A's values or groups: {lb:#?}"
    );
    // a group index B does not have is a plain error with its line, never A's group
    assert!(
        lb.iter()
            .any(|l| l.starts_with("error L9") || l.starts_with("warn L9")),
        "{lb:#?}"
    );
    assert!(
        a.take_persistent()
            .is_some_and(|p| p.values.iter().any(|(k, _)| k == "keep"))
    );
    let b_keep = b.take_persistent();
    assert!(
        b_keep.as_ref().is_none_or(|p| p
            .values
            .iter()
            .all(|(k, v)| k != "keep" || *v == PersistentValue::Int(0))),
        "{b_keep:?}"
    );
}
