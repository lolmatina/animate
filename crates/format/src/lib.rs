//! AniMate file format: schema, decoding and version migrations.
//!
//! The types in [`schema`] mirror the JSON file one to one and are deliberately
//! permissive: most fields are optional, and checks that need context (does a
//! field apply to this node type, do IDs resolve, is the node order valid) are
//! done by the loader in `animate-core`. This crate only answers "is this a
//! well-formed file of a version we understand?".
//!
//! See `docs/design/phase-1-runtime.md` for the format decisions.

#[cfg(feature = "editor")]
pub mod editor;
mod error;
mod migrate;
pub mod schema;

pub use error::FormatError;
pub use schema::*;

use serde::Deserialize;

/// The file format version this build reads natively (and will write).
pub const FORMAT_VERSION: u32 = 1;

/// Parses a JSON file of any supported version into the current schema.
///
/// Files at [`FORMAT_VERSION`] are decoded straight from the text, so schema
/// errors carry line and column numbers. Older files are first migrated as a
/// JSON tree.
pub fn parse_json(json: &str) -> Result<File, FormatError> {
    #[derive(Deserialize)]
    struct Header {
        version: u32,
    }

    let Header { version } = serde_json::from_str(json).map_err(FormatError::json)?;
    if version == 0 {
        return Err(FormatError::InvalidVersion);
    }
    if version > FORMAT_VERSION {
        return Err(FormatError::TooNew {
            found: version,
            supported: FORMAT_VERSION,
        });
    }
    if version == FORMAT_VERSION {
        return serde_json::from_str(json).map_err(FormatError::json);
    }

    let mut tree: serde_json::Value = serde_json::from_str(json).map_err(FormatError::json)?;
    migrate::run(&mut tree, version, migrate::MIGRATIONS)?;
    serde_json::from_value(tree).map_err(FormatError::json)
}

/// Writes a file as JSON, leaving out every field that has its default value.
/// `pretty` indents with two spaces; otherwise the output is minified.
#[cfg(feature = "editor")]
pub fn to_json(file: &File, pretty: bool) -> String {
    let result = if pretty {
        serde_json::to_string_pretty(file)
    } else {
        serde_json::to_string(file)
    };
    // Only fails for maps with non-string keys, which the schema has none of.
    result.expect("the schema always serializes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_minimal_file() {
        let file = parse_json(r#"{ "version": 1, "artboards": [] }"#).unwrap();
        assert_eq!(file.version, 1);
        assert!(file.artboards.is_empty());
    }

    #[test]
    fn rejects_missing_version() {
        let err = parse_json(r#"{ "artboards": [] }"#).unwrap_err();
        assert!(err.to_string().contains("version"), "{err}");
    }

    #[test]
    fn rejects_version_zero() {
        let err = parse_json(r#"{ "version": 0, "artboards": [] }"#).unwrap_err();
        assert_eq!(err, FormatError::InvalidVersion);
    }

    #[test]
    fn rejects_newer_version() {
        let err = parse_json(r#"{ "version": 7, "artboards": [] }"#).unwrap_err();
        assert_eq!(
            err,
            FormatError::TooNew {
                found: 7,
                supported: FORMAT_VERSION
            }
        );
    }

    #[test]
    fn schema_errors_have_positions() {
        let err = parse_json("{ \"version\": 1,\n \"artboards\": 5 }").unwrap_err();
        assert!(err.to_string().contains("line 2"), "{err}");
    }

    #[test]
    fn parses_all_value_and_ease_forms() {
        let file = parse_json(
            r##"{ "version": 1, "artboards": [{
                "id": "ab", "name": "A", "width": 10, "height": 10,
                "nodes": [{ "id": "n", "type": "rect", "parent": null, "w": 1, "h": 1,
                            "fills": [{ "type": "solid", "color": "#fff" }] }],
                "animations": [{ "id": "a", "name": "a", "duration": 1, "loop": "pingPong",
                    "tracks": [{ "node": "n", "prop": "x", "keys": [
                        { "t": 0, "v": 1, "ease": "hold" },
                        { "t": 0.5, "v": 2, "ease": [0.4, 0, 0.2, 1] },
                        { "t": 1, "v": "#ff0000" }
                    ] }] }]
            }] }"##,
        )
        .unwrap();
        let keys = &file.artboards[0].animations[0].tracks[0].keys;
        assert_eq!(keys[0].ease, Some(Ease::Named(EaseName::Hold)));
        assert_eq!(keys[1].ease, Some(Ease::Cubic([0.4, 0.0, 0.2, 1.0])));
        assert_eq!(keys[2].v, KeyValue::Color("#ff0000".into()));
        assert_eq!(
            file.artboards[0].animations[0].loop_mode,
            LoopMode::PingPong
        );
    }
}
