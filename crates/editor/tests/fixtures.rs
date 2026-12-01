//! Every fixture opens in the editor, and:
//! - exporting gives a file the runtime loads into the same templates as the
//!   original (`docs/design/phase-2-editor.md` §8.2, projection equivalence);
//! - each artboard's projection equals the original's template;
//! - saving, opening and saving again gives the same project file.

use std::fs;

use animate_core::load_json;
use animate_editor::Editor;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");

fn fixtures() -> Vec<(String, String)> {
    let mut out: Vec<_> = fs::read_dir(FIXTURES)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read_to_string(&p).unwrap(),
            )
        })
        .collect();
    out.sort();
    assert!(!out.is_empty());
    out
}

#[test]
fn export_loads_like_the_original() {
    for (name, json) in fixtures() {
        let original = load_json(&json).unwrap();
        let editor = Editor::open(&json).unwrap_or_else(|e| panic!("{name}: {e}"));
        let exported = load_json(&editor.export().unwrap()).unwrap();
        assert_eq!(
            format!("{:?}", exported.artboards),
            format!("{:?}", original.artboards),
            "{name}"
        );
    }
}

#[test]
fn projections_match_the_original() {
    for (name, json) in fixtures() {
        let original = load_json(&json).unwrap();
        let editor = Editor::open(&json).unwrap();
        let doc = editor.doc();
        let keys: Vec<_> = doc.artboards().map(|(k, _)| k).collect();
        assert_eq!(keys.len(), original.artboards.len(), "{name}");
        for (key, template) in keys.into_iter().zip(&original.artboards) {
            let projection = editor.projection(key).unwrap();
            assert_eq!(
                format!("{:?}", projection.template()),
                format!("{template:?}"),
                "{name}"
            );
        }
    }
}

#[test]
fn save_open_save_is_stable() {
    for (name, json) in fixtures() {
        let saved = Editor::open(&json).unwrap().save();
        let again = Editor::open(&saved).unwrap().save();
        assert_eq!(saved, again, "{name}");
    }
}

#[test]
fn invalid_files_are_rejected_with_the_runtime_message() {
    let dir = format!("{FIXTURES}/invalid");
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let json = fs::read_to_string(&path).unwrap();
        let expected = load_json(&json).unwrap_err();
        let err = Editor::open(&json).err().expect("rejected");
        assert_eq!(err, expected, "{}", path.display());
    }
}
