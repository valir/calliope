//! Acceptance tests for gui-tablatures (Rust side): reading a tab's bytes, the view state in
//! `tablature.json` and adding a tab from the Player. Temp repositories and scripted dialogs only.

use calliope_gui::ipc::RepoState;
use calliope_gui::picker::ScriptedPicker;
use calliope_gui::repository::{NewTrack, Repository};
use calliope_gui::tablature_ipc::{
    do_add_tablature, do_get_tablature_view, do_read_tablature, do_set_tablature_view, LaneChange,
    TabChange, TabView, MAX_TAB_BYTES,
};
use calliope_gui::track_meta::TrackEdits;
use std::fs;
use std::path::PathBuf;

const ID: &str = "11111111-1111-4111-8111-111111111111";

struct Env {
    tmp: tempfile::TempDir,
    st: RepoState,
}

impl Env {
    /// A repository with one track listing `tabs`; `answers` are the dialog script lines, each a
    /// file name in the temp "sources" folder or `CANCEL`.
    fn new(tabs: &[&str], answers: &[&str]) -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        let sources = tmp.path().join("sources");
        fs::create_dir_all(&sources).unwrap();
        fs::write(sources.join("audio.mp3"), b"AUDIO").unwrap();
        let repo = Repository::new(&root);
        repo.ensure_layout().unwrap();
        let tablatures = tabs
            .iter()
            .map(|t| {
                let p = sources.join(t);
                fs::write(&p, format!("content of {t}")).unwrap();
                (t.to_string(), p)
            })
            .collect();
        repo.create_track(
            NewTrack {
                id: Some(ID.into()),
                edits: TrackEdits {
                    band: "Band".into(),
                    album: "Album".into(),
                    title: "Title".into(),
                    composers: vec![],
                    year: None,
                    source_url: None,
                    copyright: None,
                },
                audio_name: "backing.mp3".into(),
                tablatures,
            },
            &sources.join("audio.mp3"),
        )
        .unwrap();
        let script = tmp.path().join("answers");
        let lines: String = answers
            .iter()
            .map(|a| match *a {
                "CANCEL" => "add-tablature CANCEL\n".to_string(),
                name => format!("add-tablature {}\n", sources.join(name).display()),
            })
            .collect();
        fs::write(&script, lines).unwrap();
        let st = RepoState::new(root, Box::new(ScriptedPicker::new(script)));
        Env { tmp, st }
    }

    fn dir(&self) -> PathBuf {
        self.tmp.path().join("repo/tracks").join(ID)
    }

    fn source(&self, name: &str, content: &[u8]) {
        fs::write(self.tmp.path().join("sources").join(name), content).unwrap();
    }

    fn view(&self) -> TabView {
        do_get_tablature_view(&self.st, ID).unwrap()
    }

    fn set(&self, change: TabChange) -> Result<TabView, String> {
        do_set_tablature_view(&self.st, ID, change)
    }

    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
}

fn zoom(z: u32) -> TabChange {
    TabChange {
        zoom: Some(z),
        ..TabChange::default()
    }
}

fn active(name: &str) -> TabChange {
    TabChange {
        active: Some(name.into()),
        ..TabChange::default()
    }
}

fn lane(name: &str, lane: u32) -> TabChange {
    TabChange {
        lane: Some(LaneChange {
            name: name.into(),
            lane,
        }),
        ..TabChange::default()
    }
}

#[test]
fn read_gives_the_exact_bytes() {
    let e = Env::new(&["a.gp5"], &[]);
    let bytes: Vec<u8> = (0..=255).collect();
    fs::write(e.dir().join("a.gp5"), &bytes).unwrap();
    assert_eq!(do_read_tablature(&e.st, ID, "a.gp5").unwrap(), bytes);
}

#[test]
fn read_refuses_what_is_not_a_listed_regular_file() {
    let e = Env::new(&["a.gp5", "folder.gp5", "gone.gp5", "link.gp5"], &[]);
    fs::write(e.dir().join("player.json"), b"{}").unwrap();
    for name in [
        "other.gp5",
        "../track.json",
        "player.json",
        "track.json",
        "",
    ] {
        assert!(do_read_tablature(&e.st, ID, name).is_err(), "{name}");
    }
    fs::remove_file(e.dir().join("folder.gp5")).unwrap();
    fs::create_dir(e.dir().join("folder.gp5")).unwrap();
    assert!(do_read_tablature(&e.st, ID, "folder.gp5").is_err());
    fs::remove_file(e.dir().join("gone.gp5")).unwrap();
    assert_eq!(
        do_read_tablature(&e.st, ID, "gone.gp5").unwrap_err(),
        "gone.gp5 is missing from the track's folder. Update or remove it in the Library."
    );
    #[cfg(unix)]
    {
        fs::remove_file(e.dir().join("link.gp5")).unwrap();
        std::os::unix::fs::symlink(e.dir().join("a.gp5"), e.dir().join("link.gp5")).unwrap();
        assert!(do_read_tablature(&e.st, ID, "link.gp5").is_err());
    }
    assert!(do_read_tablature(&e.st, "../x", "a.gp5").is_err());
}

#[test]
fn read_limit_is_eight_mib() {
    let e = Env::new(&["a.gp5"], &[]);
    let file = fs::File::create(e.dir().join("a.gp5")).unwrap();
    file.set_len(MAX_TAB_BYTES).unwrap();
    assert_eq!(MAX_TAB_BYTES, 8 * 1024 * 1024);
    let got = do_read_tablature(&e.st, ID, "a.gp5").unwrap();
    assert_eq!(got.len() as u64, MAX_TAB_BYTES);
    file.set_len(MAX_TAB_BYTES + 1).unwrap();
    assert_eq!(
        do_read_tablature(&e.st, ID, "a.gp5").unwrap_err(),
        "a.gp5 is larger than 8 MB."
    );
}

#[test]
fn view_round_trip_leaves_the_other_files_alone() {
    let e = Env::new(&["a.gp5", "b.gp5"], &[]);
    fs::write(e.dir().join("player.json"), b"{\"schema_version\": 7}").unwrap();
    let track = fs::read(e.dir().join("track.json")).unwrap();
    let v = e.view();
    assert_eq!((v.active.as_deref(), v.zoom), (Some("a.gp5"), 100));
    assert!(v.lanes.is_empty() && v.note.is_none());
    assert!(!e.dir().join("tablature.json").exists());

    e.set(active("b.gp5")).unwrap();
    e.set(zoom(90)).unwrap();
    let v = e.set(lane("b.gp5", 2)).unwrap();
    assert_eq!(v, e.view());
    assert_eq!((v.active.as_deref(), v.zoom), (Some("b.gp5"), 90));
    assert_eq!(v.lanes.get("b.gp5"), Some(&2));
    assert_eq!(fs::read(e.dir().join("track.json")).unwrap(), track);
    assert_eq!(
        fs::read(e.dir().join("player.json")).unwrap(),
        b"{\"schema_version\": 7}"
    );
}

#[test]
fn view_refuses_bad_changes() {
    let e = Env::new(&["a.gp5"], &[]);
    for change in [
        zoom(49),
        zoom(201),
        active("x.gp5"),
        lane("../track.json", 0),
    ] {
        assert!(e.set(change).is_err());
    }
    assert!(!e.dir().join("tablature.json").exists());
    assert_eq!(e.set(zoom(50)).unwrap().zoom, 50);
    assert_eq!(e.set(zoom(200)).unwrap().zoom, 200);
}

#[test]
fn view_with_stale_names_uses_the_first_file_and_drops_them_on_write() {
    let e = Env::new(&["a.gp5"], &[]);
    fs::write(
        e.dir().join("tablature.json"),
        r#"{"schema_version":1,"active":"old.gp5","tabs":{"old.gp5":{"lane":1},"a.gp5":{"lane":3}}}"#,
    )
    .unwrap();
    let v = e.view();
    assert_eq!(v.active.as_deref(), Some("a.gp5"));
    assert_eq!(v.lanes.keys().collect::<Vec<_>>(), ["a.gp5"]);
    e.set(zoom(80)).unwrap();
    let text = fs::read_to_string(e.dir().join("tablature.json")).unwrap();
    assert!(!text.contains("old.gp5"), "{text}");
}

#[test]
fn view_of_a_newer_file_is_not_written() {
    let e = Env::new(&["a.gp5"], &[]);
    let text = r#"{"schema_version":2}"#;
    fs::write(e.dir().join("tablature.json"), text).unwrap();
    assert!(e.view().note.is_some());
    let v = e.set(zoom(70)).unwrap();
    assert_eq!(v.zoom, 70);
    assert!(v.note.is_some());
    assert_eq!(
        fs::read_to_string(e.dir().join("tablature.json")).unwrap(),
        text
    );
}

#[test]
fn add_first_and_second_file_and_cancel() {
    let e = Env::new(&[], &["one.gp5", "CANCEL", "two.gp"]);
    e.source("one.gp5", b"ONE");
    e.source("two.gp", b"TWO");
    assert_eq!(e.view().active, None);

    let a = do_add_tablature(&e.st, ID, None).unwrap().unwrap();
    assert_eq!(a.name, "one.gp5");
    assert_eq!(a.track.tablatures, ["one.gp5"]);
    assert_eq!(a.root, e.tmp.path().join("repo").to_string_lossy());
    assert_eq!(do_read_tablature(&e.st, ID, "one.gp5").unwrap(), b"ONE");

    let before = e.names();
    assert!(do_add_tablature(&e.st, ID, None).unwrap().is_none());
    assert_eq!(e.names(), before);

    let b = do_add_tablature(&e.st, ID, None).unwrap().unwrap();
    assert_eq!(b.track.tablatures, ["one.gp5", "two.gp"]);
}

#[test]
fn add_refuses_an_existing_name_in_another_case() {
    let e = Env::new(&["a.gp5"], &["A.GP5"]);
    e.source("A.GP5", b"other");
    let before = e.names();
    let err = do_add_tablature(&e.st, ID, None).unwrap_err();
    assert!(err.contains("is already in this track"), "{err}");
    assert_eq!(e.names(), before);
}

#[cfg(unix)]
#[test]
fn add_into_a_read_only_folder_leaves_no_copy() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new(&[], &["one.gp5"]);
    e.source("one.gp5", b"ONE");
    let before = e.names();
    fs::set_permissions(e.dir(), fs::Permissions::from_mode(0o555)).unwrap();
    let as_root = fs::File::create(e.dir().join("probe")).is_ok();
    let r = (!as_root).then(|| do_add_tablature(&e.st, ID, None));
    fs::set_permissions(e.dir(), fs::Permissions::from_mode(0o755)).unwrap();
    if let Some(r) = r {
        assert!(r.is_err());
        assert_eq!(e.names(), before);
    }
}

#[test]
fn add_keeps_names_with_diacritics_and_quotes_and_refuses_markup() {
    let good = "Ștefan's solo & refren (v2) 100%.gp5";
    let bad = "<b>.gp5";
    let e = Env::new(&[], &[good, bad]);
    e.source(good, b"GOOD");
    e.source(bad, b"BAD");
    let added = do_add_tablature(&e.st, ID, None).unwrap().unwrap();
    assert_eq!(added.name, good);
    assert_eq!(do_read_tablature(&e.st, ID, good).unwrap(), b"GOOD");
    assert_eq!(e.set(active(good)).unwrap().active.as_deref(), Some(good));

    let before = e.names();
    let err = do_add_tablature(&e.st, ID, None).unwrap_err();
    assert!(err.contains("contains the character"), "{err}");
    assert_eq!(e.names(), before);
}

/// A name near the file system's limit is either added whole or refused without a trace.
#[test]
fn add_of_a_very_long_name_leaves_nothing_half_done() {
    let name = format!("{}.gp5", "n".repeat(251));
    let e = Env::new(&[], &[name.as_str()]);
    e.source(&name, b"LONG");
    let before = e.names();
    let track = fs::read(e.dir().join("track.json")).unwrap();
    match do_add_tablature(&e.st, ID, None) {
        Ok(added) => assert_eq!(added.unwrap().name, name),
        Err(err) => {
            println!("long name refused: {err}");
            assert_eq!(e.names(), before);
            assert_eq!(fs::read(e.dir().join("track.json")).unwrap(), track);
        }
    }
}

#[cfg(unix)]
#[test]
fn a_read_only_track_folder_is_read_and_its_choices_are_refused() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new(&["a.gp5"], &[]);
    fs::set_permissions(e.dir(), fs::Permissions::from_mode(0o555)).unwrap();
    let as_root = fs::File::create(e.dir().join("probe")).is_ok();
    let got = (
        do_read_tablature(&e.st, ID, "a.gp5"),
        do_get_tablature_view(&e.st, ID),
        e.set(zoom(80)),
    );
    fs::set_permissions(e.dir(), fs::Permissions::from_mode(0o755)).unwrap();
    if as_root {
        return;
    }
    assert_eq!(got.0.unwrap(), b"content of a.gp5");
    assert_eq!(got.1.unwrap().zoom, 100);
    let err = got.2.unwrap_err();
    assert!(err.contains("cannot write tablature.json"), "{err}");
    assert!(!e.dir().join("tablature.json").exists());
}
